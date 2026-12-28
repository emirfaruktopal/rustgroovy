//! Collections, arrays, string builders and the exceptions that exist here, of
//! which both sides have a copy.
//!
//! Only one side runs at a time. When it hands over, it tells the other one what
//! changed in the meantime.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;

use rustgroovy_runtime::{
    Array, Buffer, Class, Handle, Heap, Instance, List, Map, Object, Result, Set, Table,
    TextBuilder, Value, table_ids,
};

use crate::{Jvm, State, cannot_pass, invalid, put_int, put_text};

/// How deep collections can lie in each other.
const MAX_DEPTH: usize = 500;

/// With fewer shared objects than this, it is not worth looking for garbage.
const MIN_LIMIT: usize = 50;

/// The objects in the JVM that the script uses, by their numbers there.
#[derive(Debug, Default)]
pub(crate) struct Objects {
    /// Those that stay in the JVM.
    opaque: HashMap<i32, Value>,
    shared: BTreeMap<i32, Shared>,
    /// The numbers of `shared`.
    numbers: HashMap<Handle, i32>,
    next: i32,
    /// What the JVM can forget.
    released: Vec<i32>,
    /// How many shared objects are worth looking for garbage.
    limit: usize,
}

#[derive(Debug)]
struct Shared {
    value: Value,
    /// The structural changes that the JVM knows about.
    changes: u32,
}

/// What a request tells about collections.
#[derive(Debug, Default)]
pub(crate) struct Changes {
    /// Collections that the JVM does not know yet.
    added: Vec<Handle>,
    /// The collections in `contents`.
    seen: HashSet<Handle>,
    contents: Vec<u8>,
    depth: usize,
}

/// The structural changes of a collection.
fn changes(heap: &Heap, value: Value) -> u32 {
    let table = heap.table(value).map(Table::changes);
    table.or(heap.list_changes(value)).unwrap_or(0)
}

/// Whether both sides can have a copy of an object.
fn is_shared(object: &Object) -> bool {
    match object {
        Object::List(List { class, .. })
        | Object::Map(Map { class, .. })
        | Object::Set(Set { class, .. }) => is_shared_class(*class),
        Object::Array(_) | Object::Buffer(_) => true,
        Object::Instance(object) => is_exception(object.class),
        _ => false,
    }
}

/// The classes that no script can name.
pub(crate) fn class(name: &str) -> Option<Class> {
    let mut classes = [
        Class::ArraysList,
        Class::UnmodifiableList,
        Class::UnmodifiableMap,
    ]
    .into_iter();
    classes.find(|class| class.name() == name)
}

/// Whether this is an exception of a library that is known here as well.
fn is_exception(class: Class) -> bool {
    class.is_throwable() && !class.is_java() && class.index().is_none()
}

fn is_shared_class(class: Class) -> bool {
    matches!(
        class,
        Class::ArrayList
            | Class::ArraysList
            | Class::UnmodifiableList
            | Class::LinkedHashMap
            | Class::HashMap
            | Class::TreeMap
            | Class::UnmodifiableMap
            | Class::LinkedHashSet
            | Class::HashSet
            | Class::TreeSet
            | Class::StringBuffer
            | Class::StringBuilder
    ) || class.element().is_some()
        || is_exception(class)
}

/// An empty collection of a class, whose contents follow.
fn empty(class: Class) -> Object {
    match class {
        Class::LinkedHashMap | Class::HashMap | Class::UnmodifiableMap => Object::Map(Map {
            class,
            table: Table::default(),
        }),
        Class::TreeMap => Object::Map(Map {
            class,
            table: Table::sorted(),
        }),
        Class::LinkedHashSet | Class::HashSet => Object::Set(Set {
            class,
            table: Table::default(),
        }),
        Class::StringBuffer | Class::StringBuilder => Object::Buffer(Buffer {
            class,
            text: TextBuilder::new(),
        }),
        _ if is_exception(class) => Object::Instance(Box::new(Instance {
            class,
            fields: vec![Value::Null; 2],
            captured: Default::default(),
        })),
        _ if class.element().is_some() => Object::Array(Array {
            class,
            items: Vec::new(),
        }),
        _ => Object::List(List {
            class,
            items: Vec::new(),
            changes: 0,
        }),
    }
}

impl Objects {
    pub(crate) fn should_collect(&self) -> bool {
        self.shared.len() > self.limit.max(MIN_LIMIT)
    }

    /// The collections whose changes the JVM does not know yet.
    pub(crate) fn unsent(&self, heap: &Heap) -> Vec<Value> {
        let values = self.shared.values().map(|shared| shared.value);
        values.filter(|value| !heap.is_unchanged(*value)).collect()
    }

    /// Forgets the objects that were collected.
    pub(crate) fn release(&mut self, heap: &Heap) {
        let released = &mut self.released;
        self.opaque.retain(|number, value| {
            let is_used = heap.contains(*value);
            if !is_used {
                released.push(*number);
            }
            is_used
        });
        let numbers = &mut self.numbers;
        numbers.retain(|handle, number| {
            let is_used = heap.contains(Value::Object(*handle));
            if !is_used {
                released.push(*number);
            }
            is_used
        });
        self.shared.retain(|_, shared| heap.contains(shared.value));
        // Each call compares all of them, while a collection goes through the heap.
        self.limit = (self.shared.len() * 2).max(heap.len() / 100);
    }
}

impl Jvm {
    /// Writes the number of a collection and remembers to send its contents if
    /// the JVM does not know them.
    pub(crate) fn put_shared(
        &self,
        state: &mut State,
        heap: &Heap,
        out: &mut Vec<u8>,
        changes: &mut Changes,
        value: Value,
    ) -> Result<bool> {
        let Value::Object(handle) = value else {
            return Ok(false);
        };
        if !is_shared(heap.get(handle)) {
            return Ok(false);
        }
        self.put_contents(state, heap, changes, handle)?;
        out.push(b'o');
        put_int(out, state.objects.numbers[&handle]);
        Ok(true)
    }

    /// Sends a collection after those in it, because their hash codes decide
    /// about their places.
    fn put_contents(
        &self,
        state: &mut State,
        heap: &Heap,
        changes: &mut Changes,
        handle: Handle,
    ) -> Result<()> {
        let value = Value::Object(handle);
        let known = state.objects.numbers.get(&handle).copied();
        if known.is_some() && heap.is_unchanged(value) || !changes.seen.insert(handle) {
            return Ok(());
        }
        if changes.depth == MAX_DEPTH {
            return Err(cannot_pass("so many collections in each other"));
        }
        let number = known.unwrap_or_else(|| {
            let number = state.objects.next;
            state.objects.next += 1;
            state.objects.numbers.insert(handle, number);
            changes.added.push(handle);
            number
        });
        changes.depth += 1;
        let known = state.objects.shared.get(&number);
        let is_resized = known.is_none_or(|known| known.changes != self::changes(heap, value));
        let mut out = Vec::new();
        put_int(&mut out, number);
        out.push(is_resized.into());
        match heap.object(value) {
            Some(Object::Buffer(buffer)) => {
                put_text(&mut out, buffer.text.clone().finish().units());
            }
            Some(Object::Instance(exception)) => {
                self.put_value(state, heap, &mut out, changes, exception.fields[1])?;
            }
            Some(Object::Map(Map { class, table }) | Object::Set(Set { class, table })) => {
                let is_map = matches!(heap.object(value), Some(Object::Map(_)));
                put_int(&mut out, table.java_capacity() as i32);
                put_int(&mut out, table.len() as i32);
                // The order in which they were added also decides about the order
                // of a `HashMap`.
                let ids = match class {
                    Class::TreeMap | Class::TreeSet => table_ids(table, *class),
                    _ => table.ids().collect(),
                };
                for id in ids {
                    let key = table.key(id).unwrap_or(Value::Null);
                    self.put_value(state, heap, &mut out, changes, key)?;
                    if is_map {
                        let value = table.value(id).unwrap_or(Value::Null);
                        self.put_value(state, heap, &mut out, changes, value)?;
                    }
                }
            }
            _ => {
                let items = heap.items(value).unwrap_or_default();
                put_int(&mut out, items.len() as i32);
                for item in items {
                    self.put_value(state, heap, &mut out, changes, *item)?;
                }
            }
        }
        changes.depth -= 1;
        changes.contents.extend(out);
        Ok(())
    }

    /// Adds what the script changed and the JVM does not know.
    pub(crate) fn put_unsent(
        &self,
        state: &mut State,
        heap: &Heap,
        changes: &mut Changes,
    ) -> Result<()> {
        for value in state.objects.unsent(heap) {
            if let Value::Object(handle) = value {
                self.put_contents(state, heap, changes, handle)?;
            }
        }
        Ok(())
    }

    /// The message with all changes, or nothing if there are none. Afterwards the
    /// JVM is taken to know them.
    pub(crate) fn changes_message(
        &self,
        state: &mut State,
        heap: &mut Heap,
        changes: Changes,
    ) -> Result<Vec<u8>> {
        if changes.seen.is_empty() && state.objects.released.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = vec![b'S'];
        put_int(&mut out, state.objects.released.len() as i32);
        for number in &state.objects.released {
            put_int(&mut out, *number);
        }
        put_int(&mut out, changes.added.len() as i32);
        for handle in &changes.added {
            let value = Value::Object(*handle);
            let class = value.class(heap).unwrap_or(Class::Object);
            put_int(&mut out, state.objects.numbers[handle]);
            put_int(&mut out, self.number(state, class)?);
            put_int(&mut out, heap.items(value).map_or(0, <[Value]>::len) as i32);
            if let Some(Object::Instance(exception)) = heap.object(value) {
                let message = exception.fields[0];
                self.put_value(state, heap, &mut out, &mut Changes::default(), message)?;
            }
        }
        put_int(&mut out, changes.seen.len() as i32);
        out.extend(changes.contents);
        state.objects.released.clear();
        for handle in changes.seen {
            let value = Value::Object(handle);
            let changes = self::changes(heap, value);
            heap.mark_unchanged(value);
            let number = state.objects.numbers[&handle];
            let shared = Shared { value, changes };
            state.objects.shared.insert(number, shared);
        }
        Ok(out)
    }

    /// Takes back the numbers of a request that is not sent.
    pub(crate) fn forget(state: &mut State, changes: &Changes) {
        for handle in &changes.added {
            state.objects.numbers.remove(handle);
        }
        state.objects.next -= changes.added.len() as i32;
    }
}

impl State {
    /// The value for an object in the JVM, which is always the same.
    pub(crate) fn object(
        &mut self,
        heap: &mut Heap,
        number: i32,
        class: Class,
    ) -> io::Result<Value> {
        if let Some(known) = self.objects.opaque.get(&number) {
            return Ok(*known);
        }
        if let Some(known) = self.objects.shared.get(&number) {
            return Ok(known.value);
        }
        self.objects.next = number + 1;
        if is_shared_class(class) {
            let value = heap.allocate(empty(class));
            if let Value::Object(handle) = value {
                self.objects.numbers.insert(handle, number);
            }
            self.objects
                .shared
                .insert(number, Shared { value, changes: 0 });
            return Ok(value);
        }
        if !class.is_java() {
            let class = class.name();
            return Err(invalid(&format!("no objects of {class} from Java")));
        }
        let object = Instance {
            class,
            fields: vec![Value::Integer(number)],
            captured: Default::default(),
        };
        let object = heap.allocate(Object::Instance(Box::new(object)));
        self.objects.opaque.insert(number, object);
        Ok(object)
    }

    /// Reads what Java code changed.
    pub(crate) fn take_changes(&mut self, heap: &mut Heap) -> io::Result<()> {
        for number in self.running()?.ints()? {
            self.closures.remove(number);
        }
        while self.running()?.byte()? != 0 {
            let (number, class) = (self.running()?.int()?, self.running()?.int()?);
            let class = self.numbered(class)?;
            let value = self.object(heap, number, class)?;
            let is_resized = self.running()?.byte()? != 0;
            self.take_contents(heap, value, class, is_resized)?;
            heap.mark_unchanged(value);
            let changes = changes(heap, value);
            self.objects
                .shared
                .insert(number, Shared { value, changes });
        }
        Ok(())
    }

    fn take_contents(
        &mut self,
        heap: &mut Heap,
        value: Value,
        class: Class,
        is_resized: bool,
    ) -> io::Result<()> {
        if let Some(Object::Buffer(_)) = heap.object(value) {
            let text = self.running()?.text()?;
            heap.grew(text.len() * 2);
            if let Some(Object::Buffer(buffer)) = heap.object_mut(value) {
                buffer.text = TextBuilder::new();
                buffer.text.push_text(&text);
            }
            return Ok(());
        }
        if heap.table(value).is_some() {
            // The class of a `TreeSet` has another definition for scripts.
            let class = value.class(heap).unwrap_or(class);
            return self.take_table(heap, value, class, is_resized);
        }
        if self.running()?.byte()? != 0 {
            // Only the items that changed.
            while let Ok(index) = usize::try_from(self.running()?.int()?) {
                let item = self.value(heap)?;
                let items = match heap.object_mut(value) {
                    Some(Object::List(list)) => &mut list.items,
                    Some(Object::Array(array)) => &mut array.items,
                    _ => return Err(invalid("unknown collection from Java")),
                };
                let place = items.get_mut(index);
                *place.ok_or_else(|| invalid("unknown item from Java"))? = item;
            }
            return Ok(());
        }
        let len = self.running()?.int()?;
        let mut items = Vec::new();
        for _ in 0..len {
            items.push(self.value(heap)?);
        }
        heap.grew(items.len() * size_of::<Value>());
        match heap.object_mut(value) {
            Some(Object::List(list)) => {
                list.items = items;
                list.changes = list.changes.wrapping_add(is_resized.into());
            }
            Some(Object::Array(array)) => array.items = items,
            Some(Object::Instance(exception)) => exception.fields = items,
            _ => return Err(invalid("unknown collection from Java")),
        }
        Ok(())
    }

    fn take_table(
        &mut self,
        heap: &mut Heap,
        value: Value,
        class: Class,
        is_resized: bool,
    ) -> io::Result<()> {
        let is_map = matches!(heap.object(value), Some(Object::Map(_)));
        let (capacity, len) = (self.running()?.int()?, self.running()?.int()?);
        let mut entries = Vec::new();
        for _ in 0..len {
            let (place, hash) = (self.running()?.int()?, self.running()?.int()?);
            let key = self.value(heap)?;
            let item = if is_map {
                self.value(heap)?
            } else {
                Value::Null
            };
            entries.push((usize::try_from(place).ok(), hash, key, item));
        }
        heap.grew(entries.len() * 4 * size_of::<Value>());
        let table = heap.table_mut(value);
        let table = table.ok_or_else(|| invalid("unknown collection from Java"))?;
        table.grow_java_capacity(capacity as usize);
        let old = table_ids(table, class);
        let kept: HashSet<usize> = entries.iter().filter_map(|entry| entry.0).collect();
        for (place, id) in old.iter().enumerate() {
            if !kept.contains(&place) {
                table.remove(*id);
            }
        }
        let is_sorted = matches!(class, Class::TreeMap | Class::TreeSet);
        let mut order = Vec::new();
        for (at, (place, hash, key, item)) in entries.iter().enumerate() {
            match place.and_then(|place| old.get(place)) {
                Some(id) => {
                    table.set_value(*id, *item);
                    order.push(*id);
                    continue;
                }
                None if is_sorted => table.insert_sorted(at, *key, *item),
                None => table.insert(*hash, *key, *item),
            }
            order.extend(table.ids().next_back());
        }
        if table_ids(table, class) != order {
            // Java moved entries to other places.
            table.clear();
            for (at, (_, hash, key, item)) in entries.iter().enumerate() {
                if is_sorted {
                    table.insert_sorted(at, *key, *item)
                } else {
                    table.insert(*hash, *key, *item)
                }
            }
        } else if is_resized && entries.len() == old.len() && kept.len() == old.len() {
            table.changed();
        }
        Ok(())
    }
}
