use std::cell::OnceCell;
use std::rc::Rc;

use crate::Value;

/// The entries of a map or set in the order in which they were added.
///
/// The table does not compare keys itself, because that can run code of the
/// script. [`find_key`](crate::find_key) and the like do it.
#[derive(Debug, Clone, Default)]
pub struct Table {
    /// Places in `entries` plus one, or 0. The number is a power of two.
    buckets: Vec<u32>,
    entries: Vec<Entry>,
    live: usize,
    next_id: u64,
    changes: u32,
    /// How many buckets a `HashMap` of Java would have, which decides its order.
    java_buckets: usize,
    /// What `java_ids` returned since the last change.
    java_order: OnceCell<Rc<Vec<u64>>>,
    /// The ids of a sorted map in the order of its keys.
    sorted: Option<Rc<Vec<u64>>>,
    /// Whether this is a copy of a map that stays in a JVM.
    pub is_copy: bool,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    id: u64,
    hash: i32,
    key: Value,
    value: Value,
    live: bool,
}

/// Where a search for a key continues.
#[derive(Debug, Clone, Copy)]
pub struct Probe {
    hash: i32,
    bucket: usize,
}

impl Table {
    /// An empty table like a `HashMap` of Java that was created with space for
    /// this many entries.
    pub fn with_java_capacity(capacity: usize) -> Self {
        Self {
            java_buckets: capacity.next_power_of_two(),
            ..Self::default()
        }
    }

    /// Chooses the number of buckets like `HashMap.putAll`, which makes room for
    /// this many entries if nothing was ever added.
    pub fn reserve_like_java(&mut self, count: usize) {
        if self.next_id == 0 && count > 0 {
            let buckets = (count * 4).div_ceil(3).next_power_of_two();
            self.java_buckets = self.java_buckets.max(buckets);
        }
    }

    /// How many buckets a `HashMap` of Java would have, or 0 before that is known.
    pub fn java_capacity(&self) -> usize {
        self.java_buckets
    }

    /// Makes the table at least as large as one of Java.
    pub fn grow_java_capacity(&mut self, capacity: usize) {
        self.java_buckets = self.java_buckets.max(capacity);
        self.java_order.take();
    }

    /// An empty table for a sorted map. The caller sorts the keys.
    pub fn sorted() -> Self {
        Self {
            sorted: Some(Rc::default()),
            ..Self::default()
        }
    }

    /// The ids of a sorted map in the order of its keys.
    pub fn sorted_ids(&self) -> Option<&Rc<Vec<u64>>> {
        self.sorted.as_ref()
    }

    /// Adds an entry to a sorted map as number `at`.
    pub fn insert_sorted(&mut self, at: usize, key: Value, value: Value) {
        // Nothing looks for the hash code, so any one that spreads the entries does.
        self.insert(self.next_id as i32, key, value);
        if let Some(sorted) = &mut self.sorted {
            let sorted = Rc::make_mut(sorted);
            if let Some(id) = sorted.pop() {
                sorted.insert(at, id);
            }
        }
    }

    /// The number of entries.
    pub fn len(&self) -> usize {
        self.live
    }

    /// Whether there are no entries.
    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    /// Counts how often entries were added or removed.
    pub fn changes(&self) -> u32 {
        self.changes
    }

    /// Counts a change that left no trace.
    pub fn changed(&mut self) {
        self.changes = self.changes.wrapping_add(1);
        self.java_order.take();
    }

    fn bucket(&self, hash: i32) -> usize {
        let hash = (hash as u32).wrapping_mul(0x9e37_79b9);
        (hash ^ (hash >> 15)) as usize & (self.buckets.len() - 1)
    }

    /// Starts to search for a key with this hash code.
    pub fn probe(&self, hash: i32) -> Probe {
        let bucket = if self.buckets.is_empty() {
            0
        } else {
            self.bucket(hash)
        };
        Probe { hash, bucket }
    }

    /// The next entry whose key has the hash code.
    pub fn candidate(&self, probe: &mut Probe) -> Option<u64> {
        loop {
            let at = *self.buckets.get(probe.bucket)?;
            if at == 0 {
                return None;
            }
            probe.bucket = (probe.bucket + 1) & (self.buckets.len() - 1);
            let entry = &self.entries[at as usize - 1];
            if entry.live && entry.hash == probe.hash {
                return Some(entry.id);
            }
        }
    }

    fn place(&self, id: u64) -> Option<usize> {
        let at = self.entries.binary_search_by_key(&id, |entry| entry.id);
        at.ok().filter(|&at| self.entries[at].live)
    }

    /// The key of an entry that was found.
    pub fn key(&self, id: u64) -> Option<Value> {
        self.place(id).map(|at| self.entries[at].key)
    }

    /// The value of an entry that was found.
    pub fn value(&self, id: u64) -> Option<Value> {
        self.place(id).map(|at| self.entries[at].value)
    }

    /// Replaces the value of an entry.
    pub fn set_value(&mut self, id: u64, value: Value) {
        if let Some(at) = self.place(id) {
            self.entries[at].value = value;
        }
    }

    /// Adds an entry. The key must not exist yet.
    pub fn insert(&mut self, hash: i32, key: Value, value: Value) {
        if (self.entries.len() + 1) * 2 > self.buckets.len() {
            self.rebuild();
        }
        let mut bucket = self.bucket(hash);
        while self.buckets[bucket] != 0 {
            bucket = (bucket + 1) & (self.buckets.len() - 1);
        }
        self.entries.push(Entry {
            id: self.next_id,
            hash,
            key,
            value,
            live: true,
        });
        self.buckets[bucket] = self.entries.len() as u32;
        if let Some(sorted) = &mut self.sorted {
            Rc::make_mut(sorted).push(self.next_id);
        }
        self.next_id += 1;
        self.live += 1;
        self.changed();
        if self.java_buckets == 0 {
            self.java_buckets = 16;
        }
        while self.live * 4 > self.java_buckets * 3 {
            self.java_buckets *= 2;
        }
    }

    /// Makes room and forgets removed entries.
    fn rebuild(&mut self) {
        self.entries.retain(|entry| entry.live);
        let size = ((self.entries.len() + 1) * 4).next_power_of_two().max(8);
        self.buckets.clear();
        self.buckets.resize(size, 0);
        for at in 0..self.entries.len() {
            let mut bucket = self.bucket(self.entries[at].hash);
            while self.buckets[bucket] != 0 {
                bucket = (bucket + 1) & (size - 1);
            }
            self.buckets[bucket] = at as u32 + 1;
        }
    }

    /// Removes an entry.
    pub fn remove(&mut self, id: u64) {
        if let Some(at) = self.place(id) {
            self.entries[at].live = false;
            if let Some(sorted) = &mut self.sorted {
                Rc::make_mut(sorted).retain(|other| *other != id);
            }
            self.live -= 1;
            self.changed();
        }
    }

    /// Removes all entries.
    pub fn clear(&mut self) {
        self.buckets.clear();
        self.entries.clear();
        if let Some(sorted) = &mut self.sorted {
            Rc::make_mut(sorted).clear();
        }
        self.live = 0;
        self.changed();
    }

    /// The first entry that was added after the one with this id.
    pub fn after(&self, id: Option<u64>) -> Option<u64> {
        let start = match id {
            Some(id) => self.entries.partition_point(|entry| entry.id <= id),
            None => 0,
        };
        let entry = self.entries[start..].iter().find(|entry| entry.live)?;
        Some(entry.id)
    }

    /// The ids of all entries, in the order in which they were added.
    pub fn ids(&self) -> impl DoubleEndedIterator<Item = u64> + '_ {
        let live = self.entries.iter().filter(|entry| entry.live);
        live.map(|entry| entry.id)
    }

    /// The ids of all entries, in the order in which a `HashMap` of Java has
    /// them.
    pub fn java_ids(&self) -> &Rc<Vec<u64>> {
        self.java_order
            .get_or_init(|| Rc::new(self.sort_like_java()))
    }

    fn sort_like_java(&self) -> Vec<u64> {
        let mask = self.java_buckets.max(1) as u32 - 1;
        let mut ids: Vec<(u32, u64)> = self
            .entries
            .iter()
            .filter(|entry| entry.live)
            .map(|entry| {
                let hash = entry.hash as u32;
                ((hash ^ (hash >> 16)) & mask, entry.id)
            })
            .collect();
        ids.sort_unstable();
        ids.into_iter().map(|(_, id)| id).collect()
    }

    /// All keys and values.
    pub fn values(&self) -> impl Iterator<Item = Value> + '_ {
        let live = self.entries.iter().filter(|entry| entry.live);
        live.flat_map(|entry| [entry.key, entry.value])
    }

    /// Roughly how many bytes the table uses.
    pub(crate) fn size(&self) -> usize {
        self.buckets.len() * size_of::<u32>() + self.entries.len() * size_of::<Entry>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(table: &Table, key: i32) -> Option<u64> {
        let mut probe = table.probe(key % 4);
        while let Some(id) = table.candidate(&mut probe) {
            if table.key(id) == Some(Value::Integer(key)) {
                return Some(id);
            }
        }
        None
    }

    #[test]
    fn keeps_the_order_of_entries() {
        let mut table = Table::default();
        for key in 0..100 {
            table.insert(key % 4, Value::Integer(key), Value::Integer(-key));
        }
        for key in (0..100).step_by(3) {
            let id = find(&table, key).expect("the key");
            table.remove(id);
            assert_eq!(find(&table, key), None);
        }
        for key in 100..200 {
            table.insert(key % 4, Value::Integer(key), Value::Integer(-key));
        }
        let keys: Vec<_> = table.ids().filter_map(|id| table.key(id)).collect();
        let expected = (0..200).filter(|key| *key >= 100 || key % 3 != 0);
        assert_eq!(keys, expected.map(Value::Integer).collect::<Vec<_>>());
        assert_eq!(table.len(), keys.len());
        let id = find(&table, 151).expect("the key");
        assert_eq!(table.value(id), Some(Value::Integer(-151)));
        assert_eq!(table.after(None), find(&table, 1));
        assert_eq!(table.after(Some(id)), find(&table, 152));
    }
}
