//! Goes through the items of any value.

use crate::{Class, Entry, Fault, Host, Object, Result, Table, Text, Value};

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
    /// The matches of a matcher, and whether the search has started.
    Matches(bool),
    Table {
        map: Value,
        part: Part,
        /// The entry after the next one is only known afterwards, so that
        /// removing the last one ends the loop like in Java.
        next: Option<u64>,
        /// The rest in the order of a `HashMap`, the next one last.
        order: Option<Vec<u64>>,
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
fn changed() -> Box<Fault> {
    Box::new(Fault::Exception {
        class: "java.util.ConcurrentModificationException",
        message: None,
    })
}

/// Whether a map or set of this class has the order of a hash table of Java.
pub(crate) fn has_java_order(class: Class) -> bool {
    matches!(class, Class::HashMap | Class::HashSet)
}

/// The entries of a map or set in the order in which Java goes through them.
pub fn ordered_ids(host: &dyn Host, value: Value) -> Vec<u64> {
    let table = host.table(value);
    match value.class(host.heap()) {
        Some(class) if has_java_order(class) => table.java_ids(),
        _ => table.ids().collect(),
    }
}

impl Cursor {
    /// Starts with the first item. Null has no items, a map has its entries, a
    /// string its characters as strings, and any other value is its only item.
    pub fn new(host: &dyn Host, source: Value) -> Result<Self> {
        let table = |map: Value, part: Part, class: Class| {
            let table: &Table = host.table(map);
            let mut order = has_java_order(class).then(|| {
                let mut ids = table.java_ids();
                ids.reverse();
                ids
            });
            let next = match &mut order {
                Some(ids) => ids.pop(),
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
            Some(Object::GString(_)) => {
                return host.unsupported("going through the items of this value");
            }
            _ => State::Once(Some(source).filter(|value| *value != Value::Null)),
        };
        Ok(Self { source, state })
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

    /// The next item. Nothing keeps entries and characters.
    pub fn next(&mut self, host: &mut dyn Host) -> Result<Option<Value>> {
        let source = self.source;
        Ok(match &mut self.state {
            State::List { at, changes } => {
                let Some(Object::List(list)) = host.object(source) else {
                    unreachable!("a list stays a list")
                };
                if *at == list.items.len() {
                    return Ok(None);
                }
                if *changes != list.changes {
                    return Err(changed());
                }
                *at += 1;
                list.items.get(*at - 1).copied()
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
                    Some(ids) => ids.pop(),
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
                if let Some(Object::List(list)) = host.object(self.source) {
                    *changes = list.changes;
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
    if let Some(items) = host.heap().items(value) {
        return Ok(items.to_vec());
    }
    let mut cursor = Cursor::new(host, value)?;
    let mut items = Vec::new();
    while let Some(item) = cursor.next(host)? {
        items.push(item);
    }
    Ok(items)
}
