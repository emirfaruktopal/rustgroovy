//! Goes through the items of any value.

use std::collections::VecDeque;
use std::rc::Rc;

use crate::{
    Class, Entry, Fault, Host, List, Object, Result, Table, Text, Value, find_key, is_true, map_put,
};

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
    /// What a method such as `take` makes of the iterator that is the source.
    Derived(Derived),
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

/// An iterator that takes its items from another one when it needs them. What it
/// takes in advance follows Groovy, because the other one can still be used.
#[derive(Debug, Clone)]
pub enum Derived {
    /// So many items.
    Take(i32),
    /// The items before the first one that the closure rejects, and the next one.
    TakeWhile(Value, Option<Value>),
    /// An item that was already taken, then the rest.
    After(Option<Value>),
    /// All but the last items: those that were taken, and how many to leave.
    DropRight(VecDeque<Value>, usize),
    /// All but the last item: the next one, and whether another one follows.
    Init(Value, bool),
    /// Pairs of an item and its number, which comes first if this is true.
    Indexed(i32, bool),
    /// The set of items that were there, and the next one.
    Unique(Value, Option<Value>),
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

    /// Takes the items of an iterator in another way.
    pub fn derived(iterator: Value, derived: Derived) -> Self {
        Self {
            source: iterator,
            state: State::Derived(derived),
        }
    }

    /// Adds all values that the cursor uses.
    pub(crate) fn trace(&self, out: &mut Vec<Value>) {
        out.push(self.source);
        match &self.state {
            State::Derived(Derived::TakeWhile(value, next) | Derived::Unique(value, next)) => {
                out.push(*value);
                out.extend(*next);
            }
            State::Derived(Derived::After(next)) => out.extend(*next),
            State::Derived(Derived::DropRight(items, _)) => out.extend(items),
            State::Derived(Derived::Init(next, _)) => out.push(*next),
            _ => {}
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
            State::Through(iterator) => has_next(host, *iterator)?,
            State::Derived(derived) => match derived {
                Derived::Take(count) => *count > 0 && has_next(host, self.source)?,
                Derived::After(None) | Derived::Indexed(..) => has_next(host, self.source)?,
                Derived::After(Some(_)) => true,
                Derived::TakeWhile(_, next) | Derived::Unique(_, next) => next.is_some(),
                Derived::DropRight(items, left) => items.len() > *left,
                Derived::Init(_, more) => *more,
            },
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
            State::Derived(derived) => return derived.next(host, source),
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

fn has_next(host: &mut dyn Host, iterator: Value) -> Result<bool> {
    let more = host.invoke(iterator, "hasNext", &[])?;
    is_true(host, more)
}

/// Takes the next item of an iterator and keeps it.
fn take(host: &mut dyn Host, iterator: Value) -> Result<Value> {
    let item = host.invoke(iterator, "next", &[])?;
    host.keep(item);
    Ok(item)
}

/// The same, or `None` if there is none.
fn take_next(host: &mut dyn Host, iterator: Value) -> Result<Option<Value>> {
    Ok(match has_next(host, iterator)? {
        true => Some(take(host, iterator)?),
        false => None,
    })
}

impl Derived {
    /// All items before the first one that the closure rejects.
    pub fn take_while(host: &mut dyn Host, iterator: Value, closure: Value) -> Result<Self> {
        let next = accepted(host, iterator, closure)?;
        Ok(Self::TakeWhile(closure, next))
    }

    /// The first item that the closure rejects, and all after it.
    pub fn drop_while(host: &mut dyn Host, iterator: Value, closure: Value) -> Result<Self> {
        while let Some(item) = take_next(host, iterator)? {
            let result = host.call(closure, &[item])?;
            if !is_true(host, result)? {
                return Ok(Self::After(Some(item)));
            }
        }
        Ok(Self::After(None))
    }

    /// All items but this many at the end.
    pub fn drop_right(host: &mut dyn Host, iterator: Value, count: usize) -> Result<Self> {
        let mut items = VecDeque::new();
        while items.len() <= count
            && let Some(item) = take_next(host, iterator)?
        {
            items.push_back(item);
        }
        Ok(Self::DropRight(items, count))
    }

    /// All items but the last one, or `None` if there are no items.
    pub fn init(host: &mut dyn Host, iterator: Value) -> Result<Option<Self>> {
        let Some(first) = take_next(host, iterator)? else {
            return Ok(None);
        };
        Ok(Some(Self::Init(first, has_next(host, iterator)?)))
    }

    /// The items that are not yet in this empty set.
    pub fn unique(host: &mut dyn Host, iterator: Value, seen: Value) -> Result<Self> {
        let next = unseen(host, iterator, seen)?;
        Ok(Self::Unique(seen, next))
    }

    fn next(&mut self, host: &mut dyn Host, source: Value) -> Result<Option<Value>> {
        Ok(match self {
            Self::Take(count) => {
                if *count <= 0 {
                    return Ok(None);
                }
                *count -= 1;
                Some(take(host, source)?)
            }
            Self::TakeWhile(closure, next) => match next.take() {
                Some(item) => {
                    *next = accepted(host, source, *closure)?;
                    Some(item)
                }
                None => None,
            },
            Self::After(next) => match next.take() {
                Some(item) => Some(item),
                None => Some(take(host, source)?),
            },
            Self::DropRight(items, left) => {
                if items.len() <= *left {
                    return Ok(None);
                }
                items.extend(take_next(host, source)?);
                items.pop_front()
            }
            Self::Init(next, more) => {
                if !*more {
                    return Ok(None);
                }
                let item = *next;
                *next = take(host, source)?;
                *more = has_next(host, source)?;
                Some(item)
            }
            Self::Indexed(index, index_first) => {
                let Some(item) = take_next(host, source)? else {
                    return Ok(None);
                };
                let number = Value::Integer(*index);
                *index = index.wrapping_add(1);
                Some(host.heap_mut().allocate(Object::List(List {
                    class: Class::Tuple2,
                    items: match index_first {
                        true => vec![number, item],
                        false => vec![item, number],
                    },
                    changes: 0,
                })))
            }
            Self::Unique(seen, next) => match next.take() {
                Some(item) => {
                    *next = unseen(host, source, *seen)?;
                    Some(item)
                }
                None => None,
            },
        })
    }
}

/// The next item if the closure accepts it.
fn accepted(host: &mut dyn Host, iterator: Value, closure: Value) -> Result<Option<Value>> {
    let Some(item) = take_next(host, iterator)? else {
        return Ok(None);
    };
    let result = host.call(closure, &[item])?;
    Ok(is_true(host, result)?.then_some(item))
}

/// The next item that is not in the set, which then has it.
fn unseen(host: &mut dyn Host, iterator: Value, seen: Value) -> Result<Option<Value>> {
    while let Some(item) = take_next(host, iterator)? {
        if find_key(host, seen, item)?.is_none() {
            map_put(host, seen, item, Value::Null)?;
            return Ok(Some(item));
        }
    }
    Ok(None)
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
