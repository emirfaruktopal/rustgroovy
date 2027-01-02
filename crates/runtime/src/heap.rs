use std::cell::OnceCell;
use std::ops::Range;
use std::rc::Rc;

use num_bigint::BigInt;

use crate::{BigDecimal, Class, GString, List, Map, Object, Result, Set, Table, Text, Value, Zone};

/// How many items or UTF-16 units a single call adds at most. Items take 16 bytes
/// each.
pub const MAX_LENGTH: usize = 1 << 27;

/// Refers to an object on the [`Heap`]. It becomes invalid when the object is
/// collected, and using it after that is detected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Handle {
    index: u32,
    generation: u32,
}

impl Handle {
    /// A number that no other object has at the same time.
    pub(crate) fn number(self) -> i32 {
        self.index as i32 + 1
    }
}

#[derive(Debug)]
struct Slot {
    generation: u32,
    marked: bool,
    /// Whether nothing could change the object since `mark_unchanged`.
    unchanged: bool,
    object: Option<Object>,
}

/// All objects of a running script.
///
/// The heap never collects on its own. Whoever runs the script calls
/// [`collect`](Self::collect) with everything that is still in use.
#[derive(Debug)]
pub struct Heap {
    slots: Vec<Slot>,
    free: Vec<u32>,
    /// Estimated bytes allocated since the last collection.
    allocated: usize,
    /// When to collect next.
    threshold: usize,
    always_collect: bool,
    /// The default time zone, once something needs it.
    zone: OnceCell<Rc<Zone>>,
    /// Whether scripts get `Date` and other classes from Java.
    pub has_java: bool,
}

const MIN_THRESHOLD: usize = 8 << 20;

impl Default for Heap {
    fn default() -> Self {
        Self::new()
    }
}

impl Heap {
    pub fn new() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            allocated: 0,
            threshold: MIN_THRESHOLD,
            always_collect: false,
            zone: OnceCell::new(),
            has_java: false,
        }
    }

    /// Makes [`should_collect`](Self::should_collect) always say yes. This
    /// finds values that the caller of `collect` forgot.
    pub fn always_collect(&mut self) {
        self.always_collect = true;
    }

    /// What `TimeZone.getDefault()` returns.
    pub fn default_zone(&self) -> Result<Rc<Zone>> {
        if let Some(zone) = self.zone.get() {
            return Ok(zone.clone());
        }
        let zone = Rc::new(Zone::of_system()?);
        Ok(self.zone.get_or_init(|| zone).clone())
    }

    /// `TimeZone.setDefault(zone)`, where `None` stands for the one of the system.
    pub fn set_default_zone(&mut self, zone: Option<Rc<Zone>>) {
        self.zone = zone.map_or_else(OnceCell::new, OnceCell::from);
    }

    /// Whether enough was allocated for a collection to be worth it.
    pub fn should_collect(&self) -> bool {
        self.allocated >= self.threshold || self.always_collect
    }

    pub fn allocate(&mut self, object: Object) -> Value {
        self.allocated += size_of::<Slot>() + object.size();
        let index = match self.free.pop() {
            Some(index) => {
                let slot = &mut self.slots[index as usize];
                slot.unchanged = false;
                slot.object = Some(object);
                index
            }
            None => {
                self.slots.push(Slot {
                    generation: 0,
                    marked: false,
                    unchanged: false,
                    object: Some(object),
                });
                u32::try_from(self.slots.len() - 1).expect("fewer than 2^32 objects fit in memory")
            }
        };
        Value::Object(Handle {
            index,
            generation: self.slots[index as usize].generation,
        })
    }

    pub fn string(&mut self, text: impl Into<Text>) -> Value {
        self.allocate(Object::String(text.into()))
    }

    pub fn gstring(&mut self, texts: Rc<[Text]>, values: Vec<Value>) -> Value {
        self.allocate(Object::GString(GString { texts, values }))
    }

    pub fn big_integer(&mut self, value: BigInt) -> Value {
        self.allocate(Object::BigInteger(value))
    }

    pub fn big_decimal(&mut self, value: BigDecimal) -> Value {
        self.allocate(Object::BigDecimal(value))
    }

    pub fn list(&mut self, items: Vec<Value>) -> Value {
        self.allocate(Object::List(List {
            class: Class::ArrayList,
            items,
            changes: 0,
        }))
    }

    pub fn map(&mut self, class: Class, table: Table) -> Value {
        self.allocate(Object::Map(Map { class, table }))
    }

    pub fn set(&mut self, class: Class, table: Table) -> Value {
        self.allocate(Object::Set(Set { class, table }))
    }

    pub fn object(&self, value: Value) -> Option<&Object> {
        match value {
            Value::Object(handle) => Some(self.get(handle)),
            _ => None,
        }
    }

    /// The object of a value that has one, to change it. Use
    /// [`grew`](Self::grew) when it gets larger.
    pub fn object_mut(&mut self, value: Value) -> Option<&mut Object> {
        let Value::Object(handle) = value else {
            return None;
        };
        self.get(handle);
        let slot = &mut self.slots[handle.index as usize];
        slot.unchanged = false;
        slot.object.as_mut()
    }

    /// Lets [`is_unchanged`](Self::is_unchanged) say yes until something asks to
    /// change the object.
    pub fn mark_unchanged(&mut self, value: Value) {
        if let Value::Object(handle) = value {
            self.slots[handle.index as usize].unchanged = true;
        }
    }

    /// Whether an object is as it was at the last
    /// [`mark_unchanged`](Self::mark_unchanged).
    pub fn is_unchanged(&self, value: Value) -> bool {
        match value {
            Value::Object(handle) => self.slots[handle.index as usize].unchanged,
            _ => true,
        }
    }

    /// `List`, `Set`, `Map` or `Collection` for one that stays in a JVM.
    pub fn java_collection(&self, value: Value) -> Option<Class> {
        let class = value.as_instance(self)?.class;
        let mut kinds = [Class::List, Class::Set, Class::Map, Class::Collection].into_iter();
        kinds.find(|kind| class.is_java() && class.extends(*kind))
    }

    /// Whether an object is not collected yet.
    pub fn contains(&self, value: Value) -> bool {
        let Value::Object(handle) = value else {
            return true;
        };
        let slot = &self.slots[handle.index as usize];
        slot.object.is_some() && slot.generation == handle.generation
    }

    /// Counts memory that an object needs in addition.
    pub fn grew(&mut self, bytes: usize) {
        self.allocated += bytes;
    }

    /// The items of a list or array. A part of a list has none after the list
    /// has changed, see [`is_outdated`](Self::is_outdated).
    pub fn items(&self, value: Value) -> Option<&[Value]> {
        match self.object(value)? {
            Object::List(list) => Some(&list.items),
            Object::Array(array) => Some(&array.items),
            Object::SubList(_) if self.is_outdated(value) => Some(&[]),
            Object::SubList(part) => {
                let items = self.items(part.list)?;
                Some(&items[part.from..part.from + part.len])
            }
            _ => None,
        }
    }

    /// An `ArrayList`, to change it.
    pub fn list_mut(&mut self, value: Value) -> Option<&mut List> {
        match self.object_mut(value)? {
            Object::List(list) if list.class == Class::ArrayList => Some(list),
            _ => None,
        }
    }

    /// How often items were added to a list, or to the one that it is a part
    /// of, and removed from it.
    pub fn list_changes(&self, value: Value) -> Option<u32> {
        match self.object(value)? {
            Object::List(list) => Some(list.changes),
            Object::SubList(part) => self.list_changes(part.list),
            _ => None,
        }
    }

    /// Whether this is a part of a list that has changed in the meantime.
    pub fn is_outdated(&self, value: Value) -> bool {
        match self.object(value) {
            Some(Object::SubList(part)) => self.list_changes(part.list) != Some(part.changes),
            _ => false,
        }
    }

    /// The `ArrayList` with the items of a list that can change, and the place
    /// of the first one.
    fn root(&self, value: Value) -> (Value, usize) {
        match self.object(value) {
            Some(Object::SubList(part)) => (part.list, part.from),
            _ => (value, 0),
        }
    }

    /// The items of an `ArrayList` or a part of one, to replace them by others.
    pub fn items_mut(&mut self, value: Value) -> Option<&mut [Value]> {
        let len = self.items(value)?.len();
        let (root, from) = self.root(value);
        let list = self.list_mut(root)?;
        Some(&mut list.items[from..from + len])
    }

    /// Puts `new` in the place of some items of an `ArrayList` or a part of one.
    pub fn splice(&mut self, value: Value, range: Range<usize>, new: Vec<Value>) {
        let (removed, added) = (range.len(), new.len());
        let (root, from) = self.root(value);
        let Some(list) = self.list_mut(root) else {
            return;
        };
        list.items.splice(range.start + from..range.end + from, new);
        list.changes = list.changes.wrapping_add(1);
        let changes = list.changes;
        self.grew(added * size_of::<Value>());
        let mut next = Some(value);
        while let Some(Object::SubList(part)) = next.and_then(|part| self.object_mut(part)) {
            part.len = part.len + added - removed;
            part.changes = changes;
            next = part.parent;
        }
    }

    pub fn push(&mut self, list: Value, item: Value) {
        if let Some(list) = self.list_mut(list) {
            list.items.push(item);
            list.changes = list.changes.wrapping_add(1);
            self.grew(size_of::<Value>());
        }
    }

    /// The table of a map or set. A map with default values shares the one of
    /// the map it was made from.
    pub fn table(&self, value: Value) -> Option<&Table> {
        match self.object(value)? {
            Object::Map(map) => Some(&map.table),
            Object::Set(set) => Some(&set.table),
            Object::MapWithDefault { map, .. } => self.table(*map),
            _ => None,
        }
    }

    /// The table of a map or set, to change it.
    pub fn table_mut(&mut self, value: Value) -> Option<&mut Table> {
        let value = match self.object(value)? {
            Object::MapWithDefault { map, .. } => *map,
            _ => value,
        };
        match self.object_mut(value)? {
            Object::Map(map) => Some(&mut map.table),
            Object::Set(set) => Some(&mut set.table),
            _ => None,
        }
    }

    /// The object behind a handle.
    ///
    /// # Panics
    ///
    /// If the object was collected, which is a bug in the caller of
    /// [`collect`](Self::collect).
    pub fn get(&self, handle: Handle) -> &Object {
        let slot = &self.slots[handle.index as usize];
        match &slot.object {
            Some(object) if slot.generation == handle.generation => object,
            _ => panic!("an object was collected while it was still in use"),
        }
    }

    /// The objects that are not collected yet.
    pub fn objects(&self) -> impl Iterator<Item = (Handle, &Object)> {
        let slots = self.slots.iter().enumerate();
        slots.filter_map(|(index, slot)| {
            let handle = Handle {
                index: index as u32,
                generation: slot.generation,
            };
            Some((handle, slot.object.as_ref()?))
        })
    }

    pub fn len(&self) -> usize {
        self.slots.len() - self.free.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Frees every object that `roots` does not lead to.
    pub fn collect(&mut self, roots: impl IntoIterator<Item = Value>) {
        let mut pending: Vec<Value> = Vec::new();
        for root in roots {
            pending.push(root);
            while let Some(value) = pending.pop() {
                let Value::Object(handle) = value else {
                    continue;
                };
                // Checks that the handle is still valid.
                self.get(handle);
                let slot = &mut self.slots[handle.index as usize];
                if !std::mem::replace(&mut slot.marked, true)
                    && let Some(object) = &slot.object
                {
                    object.references(&mut pending);
                }
            }
        }

        let mut live = 0;
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if std::mem::take(&mut slot.marked) {
                live += size_of::<Slot>() + slot.object.as_ref().map_or(0, Object::size);
            } else if slot.object.take().is_some() && slot.generation < u32::MAX {
                // A slot whose generations are used up is not used again.
                slot.generation += 1;
                self.free.push(index as u32);
            }
        }
        self.allocated = 0;
        self.threshold = live.max(MIN_THRESHOLD);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_what_the_roots_lead_to() {
        let mut heap = Heap::new();
        let kept = heap.string("kept");
        heap.string("dropped");
        let texts: Rc<[Text]> = [Text::from("<"), Text::from(">")].into();
        let outer = heap.gstring(texts, vec![kept]);
        assert_eq!(heap.len(), 3);

        heap.collect([outer, Value::Integer(1)]);
        assert_eq!(heap.len(), 2);
        assert!(matches!(heap.object(kept), Some(Object::String(_))));

        heap.collect([]);
        assert!(heap.is_empty());
    }

    #[test]
    fn reuses_slots() {
        let mut heap = Heap::new();
        heap.string("a");
        heap.collect([]);
        let b = heap.string("b");
        assert_eq!(heap.slots.len(), 1);
        assert_eq!(b.as_string(&heap), Some(&Text::from("b")));
    }

    #[test]
    #[should_panic(expected = "collected while it was still in use")]
    fn detects_stale_handles() {
        let mut heap = Heap::new();
        let a = heap.string("a");
        heap.collect([]);
        heap.string("b");
        a.as_string(&heap);
    }

    #[test]
    fn marks_deep_structures_without_recursion() {
        let mut heap = Heap::new();
        let texts: Rc<[Text]> = [Text::from(""), Text::from("")].into();
        let mut value = heap.string("x");
        for _ in 0..200_000 {
            value = heap.gstring(texts.clone(), vec![value]);
        }
        heap.collect([value]);
        assert_eq!(heap.len(), 200_001);
    }

    #[test]
    fn asks_for_a_collection_after_many_allocations() {
        let mut heap = Heap::new();
        assert!(!heap.should_collect());
        heap.string("x".repeat(MIN_THRESHOLD));
        assert!(heap.should_collect());
        heap.collect([]);
        assert!(!heap.should_collect());
    }
}
