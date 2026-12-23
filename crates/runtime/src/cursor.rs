//! Goes through the items of any value.

use std::rc::Rc;

use crate::{Class, Entry, Fault, Host, Object, Result, Table, Text, Value, is_true};

/// Goes through the items of a value like an iterator of Java. The value must
/// be kept meanwhile.
#[derive(Debug, Clone)]
pub struct Cursor {
    source: Value,
    state: State,
}

#[derive(Debug, Clone)]
enum State {
    List {
        at: usize,
        changes: u32,
    },
    /// Arrays and ranges cannot change their size.
    Fixed(usize),
    Text(Text, usize),
    Once(Option<Value>),
    /// Another iterator, which can be an object of the script.
    Through(Value),
    /// The matches of a matcher, and whether the search has started.
    Matches(bool),
    Table {
        map: Value,
        part: Part,
        /// The entry after the next one is only known afterwards, so that
        /// removing the last one ends the loop like in Java.
        next: Option<u64>,
        /// The order of a `HashMap` or `TreeMap`, and the place after `next`.
        order: Option<(Rc<Vec<u64>>, usize)>,
        changes: u32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Key,
    Value,
    Entry,
}

/// The fault for changing a collection while something goes through it.
pub fn changed() -> Box<Fault> {
    Box::new(Fault::Exception {
        class: "java.util.ConcurrentModificationException",
        message: None,
    })
}

/// The order of the entries of a map or set of this class if it is not the one
/// in which they were added.
fn own_order(table: &Table, class: Class) -> Option<&Rc<Vec<u64>>> {
    match class {
        Class::HashMap | Class::HashSet => Some(table.java_ids()),
        _ => table.sorted_ids(),
    }
}

/// The entries of the table of a map or set of this class in the order in which
/// Java goes through them.
pub fn table_ids(table: &Table, class: Class) -> Vec<u64> {
    own_order(table, class).map_or_else(|| table.ids().collect(), |ids| ids.to_vec())
}

/// The entries of a map or set in the order in which Java goes through them.
pub fn ordered_ids(host: &dyn Host, value: Value) -> Vec<u64> {
    let table = host.table(value);
    match value.class(host.heap()) {
        Some(class) => table_ids(table, class),
        None => table.ids().collect(),
    }
}

impl Cursor {
    /// Starts with the first item. Null has no items, a map has its entries, a
    /// string its characters as strings, and any other value is its only item.
    ///
    /// The iterator that an object of the script returns is kept.
    pub fn new(host: &mut dyn Host, source: Value) -> Result<Self> {
        let is_enum = matches!(source, Value::Class(class) if class.is_enum());
        if is_enum || source.as_instance(host.heap()).is_some() {
            return Self::of_object(host, source, is_enum);
        }
        let table = |map: Value, part: Part, class: Class| {
            let table: &Table = host.table(map);
            let order = own_order(table, class).map(|ids| (Rc::clone(ids), 1));
            let next = match &order {
                Some((ids, _)) => ids.first().copied(),
                None => table.after(None),
            };
            State::Table {
                map,
                part,
                next,
                order,
                changes: table.changes(),
            }
        };
        let state = match host.object(source) {
            Some(Object::List(list)) => State::List {
                at: 0,
                changes: list.changes,
            },
            Some(Object::SubList(part)) => {
                if host.heap().is_outdated(source) {
                    return Err(changed());
                }
                State::List {
                    at: 0,
                    changes: part.changes,
                }
            }
            Some(Object::Array(_) | Object::Range(_)) => State::Fixed(0),
            Some(Object::String(text)) => State::Text(text.clone(), 0),
            Some(Object::Map(map)) => table(source, Part::Entry, map.class),
            Some(Object::MapWithDefault { map, .. }) => {
                let class = map.class(host.heap()).unwrap_or(Class::LinkedHashMap);
                table(*map, Part::Entry, class)
            }
            Some(Object::Set(set)) => table(source, Part::Key, set.class),
            Some(Object::View(view)) => {
                let part = match view.class {
                    Class::KeySet => Part::Key,
                    Class::Values => Part::Value,
                    _ => Part::Entry,
                };
                let class = view.map.class(host.heap()).unwrap_or(Class::LinkedHashMap);
                table(view.map, part, class)
            }
            Some(Object::Matcher(_)) => State::Matches(false),
            Some(Object::Iterator(_)) => State::Through(source),
            Some(Object::GString(_)) => {
                return host.unsupported("going through the items of this value");
            }
            _ => State::Once(Some(source).filter(|value| *value != Value::Null)),
        };
        Ok(Self { source, state })
    }

    fn of_object(host: &mut dyn Host, source: Value, is_enum: bool) -> Result<Self> {
        if is_enum {
            let constants = host.invoke(source, "values", &[])?;
            host.keep(constants);
            return Self::new(host, constants);
        }
        let source = match host.heap().java_collection(source) {
            Some(Class::Map) => host.invoke(source, "entrySet", &[])?,
            _ => source,
        };
        host.keep(source);
        let iterator = host.invoke(source, "iterator", &[])?;
        host.keep(iterator);
        let is_iterator = matches!(host.object(iterator), Some(Object::Iterator(_)))
            || iterator
                .as_instance(host.heap())
                .is_some_and(|object| Some(object.class) != source.class(host.heap()))
            || iterator == source;
        if !is_iterator {
            return host.unsupported("this result of `iterator()`");
        }
        Ok(Self {
            source: iterator,
            state: State::Through(iterator),
        })
    }

    /// Goes through the characters of a text.
    pub fn of_text(text: Text) -> Self {
        Self {
            source: Value::Null,
            state: State::Text(text, 0),
        }
    }

    /// Has a value as its only item.
    pub fn once(value: Value) -> Self {
        Self {
            source: value,
            state: State::Once(Some(value)),
        }
    }

    /// The value that the cursor depends on.
    pub fn source(&self) -> Value {
        self.source
    }

    /// Whether there is another item.
    pub fn has_next(&self, host: &mut dyn Host) -> Result<bool> {
        Ok(match &self.state {
            State::List { at, .. } => match host.object(self.source) {
                Some(Object::List(list)) => *at != list.items.len(),
                Some(Object::SubList(part)) => *at != part.len,
                _ => false,
            },
            State::Fixed(at) => match host.object(self.source) {
                Some(Object::Array(array)) => *at < array.items.len(),
                Some(Object::Range(range)) => *at < range.len(),
                _ => false,
            },
            State::Text(text, at) => *at < text.len(),
            State::Once(item) => item.is_some(),
            State::Through(iterator) => {
                let more = host.invoke(*iterator, "hasNext", &[])?;
                is_true(host, more)?
            }
            State::Matches(_) => return host.unsupported("the iterator of a matcher"),
            State::Table { next, .. } => next.is_some(),
        })
    }

    /// The next item. Nothing keeps entries and characters.
    pub fn next(&mut self, host: &mut dyn Host) -> Result<Option<Value>> {
        let source = self.source;
        Ok(match &mut self.state {
            State::List { at, changes } => {
                let heap = host.heap();
                let (len, now) = match heap.object(source) {
                    Some(Object::List(list)) => (list.items.len(), Some(list.changes)),
                    Some(Object::SubList(part)) => (part.len, heap.list_changes(source)),
                    _ => unreachable!("a list stays a list"),
                };
                if *at == len {
                    return Ok(None);
                }
                if Some(*changes) != now {
                    return Err(changed());
                }
                *at += 1;
                heap.items(source)
                    .and_then(|items| items.get(*at - 1))
                    .copied()
            }
            State::Fixed(at) => {
                *at += 1;
                match host.object(source) {
                    Some(Object::Array(array)) => array.items.get(*at - 1).copied(),
                    Some(Object::Range(range)) => range.get(*at - 1),
                    _ => None,
                }
            }
            State::Text(text, at) => {
                if *at >= text.len() {
                    return Ok(None);
                }
                *at += 1;
                let item = text.slice(*at - 1, *at);
                Some(host.string(item))
            }
            State::Once(item) => item.take(),
            State::Through(iterator) => {
                let iterator = *iterator;
                if !self.has_next(host)? {
                    return Ok(None);
                }
                Some(host.invoke(iterator, "next", &[])?)
            }
            State::Matches(started) => {
                let matcher = host.matcher_mut(source);
                if !*started {
                    matcher.reset();
                    *started = true;
                }
                matcher.find().then(|| host.last_match(source))
            }
            State::Table {
                map,
                part,
                next,
                order,
                changes,
            } => {
                let Some(id) = *next else {
                    return Ok(None);
                };
                let table = host.table(*map);
                if table.changes() != *changes {
                    return Err(changed());
                }
                let key = table.key(id).unwrap_or(Value::Null);
                let value = table.value(id).unwrap_or(Value::Null);
                *next = match order {
                    Some((ids, at)) => {
                        *at += 1;
                        ids.get(*at - 1).copied()
                    }
                    None => table.after(Some(id)),
                };
                Some(match part {
                    Part::Key => key,
                    Part::Value => value,
                    Part::Entry => {
                        let map = *map;
                        host.heap_mut().allocate(Object::Entry(Entry {
                            map,
                            id,
                            key,
                            value,
                        }))
                    }
                })
            }
        })
    }

    /// Tells the cursor that its source was changed on its behalf.
    pub fn accept_changes(&mut self, host: &dyn Host) {
        match &mut self.state {
            State::List { at, changes } => {
                if let Some(now) = host.heap().list_changes(self.source) {
                    *changes = now;
                    *at -= 1;
                }
            }
            State::Table { map, changes, .. } => *changes = host.table(*map).changes(),
            _ => {}
        }
    }
}

/// The items of a value, see [`Cursor::new`]. Nothing keeps entries and
/// characters.
pub fn items_of(host: &mut dyn Host, value: Value) -> Result<Vec<Value>> {
    if host.heap().is_outdated(value) {
        return Err(changed());
    }
    let value = match host.heap().java_collection(value) {
        Some(_) => host.copy_java(value)?,
        None => value,
    };
    if let Some(items) = host.heap().items(value) {
        return Ok(items.to_vec());
    }
    let mut cursor = Cursor::new(host, value)?;
    let mut items = Vec::new();
    while let Some(item) = cursor.next(host)? {
        if let State::Through(_) = cursor.state {
            // Getting the next one can run code of the script.
            host.keep(item);
        }
        items.push(item);
    }
    Ok(items)
}
