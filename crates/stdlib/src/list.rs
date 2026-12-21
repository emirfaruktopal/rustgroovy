//! Methods of lists, sets, ranges and other collections that are not about
//! going through the items.

use rustgroovy_runtime::{
    Class, Fault, Host, List, Object, Result, Value, contains, items_of, java_equals, map_get,
    map_put, map_remove, ordered_ids, to_text,
};

use crate::callback::{is_closure, kept_items};
use crate::iterate::{no_element, similar, unsupported_operation};

/// Fails for lists that cannot change.
pub(crate) fn check_mutable(host: &dyn Host, list: Value) -> Result<()> {
    match list.class(host.heap()) {
        Some(Class::ArrayList) => Ok(()),
        Some(Class::EmptyRange | Class::GroupList | Class::ArraysList) => {
            host.unsupported("changing this list")
        }
        _ => Err(unsupported_operation()),
    }
}

/// Calls a method of a collection, or returns `None` if it is not implemented.
pub(crate) fn call(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    match host.object(receiver) {
        Some(Object::List(_)) => {
            if let Some(result) = change_list(host, receiver, name, args)? {
                return Ok(Some(result));
            }
        }
        Some(Object::Range(_)) => {
            if let Some(result) = call_range(host, receiver, name, args)? {
                return Ok(Some(result));
            }
        }
        Some(Object::Set(_) | Object::View(_)) => return call_set(host, receiver, name, args),
        Some(Object::Array(_)) => return call_array(host, receiver, name, args),
        _ => return Ok(None),
    }
    Ok(Some(match (name, args) {
        ("get", [Value::Integer(n)]) => {
            let items = match host.object(receiver) {
                Some(Object::List(list)) => &list.items,
                _ => return Ok(None),
            };
            let item = usize::try_from(*n).ok().and_then(|at| items.get(at));
            *item.ok_or_else(|| outside(*n, items.len()))?
        }
        ("reverse", []) => {
            let mut items = items_of(host, receiver)?;
            items.reverse();
            host.list(items)
        }
        ("getFirst" | "getLast", []) => {
            let items = items_of(host, receiver)?;
            let item = match name {
                "getFirst" => items.first(),
                _ => items.last(),
            };
            match item {
                Some(item) => *item,
                None => return Err(Fault::bare("java.util.NoSuchElementException")),
            }
        }
        ("toListString", []) => {
            let text = to_text(host, receiver)?;
            host.string(text)
        }
        ("asImmutable", []) if receiver.class(host.heap()) == Some(Class::ArrayList) => {
            let items = items_of(host, receiver)?;
            host.heap_mut().allocate(Object::List(List {
                class: Class::UnmodifiableList,
                items,
                changes: 0,
            }))
        }
        _ => return call_collection(host, receiver, name, args),
    }))
}

fn outside(index: i32, size: usize) -> Box<Fault> {
    Fault::out_of_bounds(format!("Index {index} out of bounds for length {size}"))
}

/// Methods of all collections and arrays.
fn call_collection(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    Ok(Some(match (name, args) {
        ("size", []) => Value::Integer(size(host, receiver)? as i32),
        ("isEmpty", []) => Value::Boolean(size(host, receiver)? == 0),
        ("contains", [item]) => Value::Boolean(contains(host, receiver, *item)?),
        ("containsAll", [others]) if others.is(host.heap(), Class::Iterable) => {
            for item in kept_items(host, *others)? {
                if !contains(host, receiver, item)? {
                    return Ok(Some(Value::Boolean(false)));
                }
            }
            Value::Boolean(true)
        }
        ("indexOf" | "lastIndexOf", [item]) if receiver.is(host.heap(), Class::List) => {
            let mut found = -1;
            for (at, other) in items_of(host, receiver)?.into_iter().enumerate() {
                let equal = match item {
                    Value::Null => other == Value::Null,
                    _ => java_equals(host, *item, other)?,
                };
                if equal {
                    found = at as i32;
                    if name == "indexOf" {
                        break;
                    }
                }
            }
            Value::Integer(found)
        }
        ("getIndices", []) => {
            let size = Value::Integer(size(host, receiver)? as i32);
            rustgroovy_runtime::new_range(host, Value::Integer(0), size, (false, true))?
        }
        _ => return Ok(None),
    }))
}

fn size(host: &mut dyn Host, value: Value) -> Result<usize> {
    Ok(match host.object(value) {
        Some(Object::List(list)) => list.items.len(),
        Some(Object::Array(array)) => array.items.len(),
        Some(Object::Range(range)) => range.len(),
        Some(Object::Set(set)) => set.table.len(),
        Some(Object::View(view)) => host.table(view.map).len(),
        _ => items_of(host, value)?.len(),
    })
}

fn change_list(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let changes = matches!(
        name,
        "add"
            | "leftShift"
            | "addAll"
            | "set"
            | "remove"
            | "removeAt"
            | "removeElement"
            | "removeAll"
            | "retainAll"
            | "removeIf"
            | "clear"
            | "pop"
            | "push"
            | "swap"
            | "addFirst"
            | "addLast"
            | "removeFirst"
            | "removeLast"
    ) || (name == "reverse" && args == [Value::Boolean(true)]);
    if !changes || !accepts(host, name, args) {
        return Ok(None);
    }
    if receiver.class(host.heap()) != Some(Class::ArrayList)
        && matches!(
            name,
            "addAll" | "remove" | "removeElement" | "removeAll" | "retainAll" | "removeIf"
        )
    {
        // Java only refuses these if they change something.
        return host.unsupported("changing this list");
    }
    check_mutable(host, receiver)?;
    if let ("removeAll" | "retainAll" | "removeIf", [arg]) = (name, args) {
        return filter_list(host, receiver, name, *arg).map(Some);
    }
    if let ("addAll", [.., added]) = (name, args) {
        let added = items_of(host, *added)?;
        let count = added.len();
        let size = size(host, receiver)?;
        let at = match args {
            [Value::Integer(at), _] => match usize::try_from(*at) {
                Ok(at) if at <= size => at,
                _ => return Err(Fault::out_of_bounds(format!("Index: {at}, Size: {size}"))),
            },
            _ => size,
        };
        if let Some(list) = host.heap_mut().list_mut(receiver) {
            list.items.splice(at..at, added);
            list.changes = list.changes.wrapping_add(1);
        }
        host.heap_mut().grew(count * size_of::<Value>());
        return Ok(Some(Value::Boolean(count > 0)));
    }
    if let ("remove" | "removeElement", [item]) = (name, args)
        && (name == "removeElement" || !matches!(item, Value::Integer(_)))
    {
        let Some(Value::Integer(at @ 0..)) = call_collection(host, receiver, "indexOf", &[*item])?
        else {
            return Ok(Some(Value::Boolean(false)));
        };
        if let Some(list) = host.heap_mut().list_mut(receiver) {
            list.items.remove(at as usize);
            list.changes = list.changes.wrapping_add(1);
        }
        return Ok(Some(Value::Boolean(true)));
    }
    if let ("add" | "leftShift" | "addLast", [item]) = (name, args) {
        host.heap_mut().push(receiver, *item);
        return Ok(Some(match name {
            "add" => Value::Boolean(true),
            "leftShift" => receiver,
            _ => Value::Null,
        }));
    }
    let Some(list) = host.heap_mut().list_mut(receiver) else {
        return Ok(None);
    };
    let size = list.items.len();
    let at = |index: &i32| match usize::try_from(*index) {
        Ok(at) if at < size => Ok(at),
        _ => Err(outside(*index, size)),
    };
    let result = match (name, args) {
        ("set", [Value::Integer(index), item]) => {
            let at = at(index)?;
            return Ok(Some(std::mem::replace(&mut list.items[at], *item)));
        }
        ("swap", [Value::Integer(a), Value::Integer(b)]) => {
            let (a, b) = (at(a)?, at(b)?);
            list.items.swap(a, b);
            return Ok(Some(receiver));
        }
        ("reverse", [_]) => {
            list.items.reverse();
            return Ok(Some(receiver));
        }
        ("add", [Value::Integer(index), item]) => {
            match usize::try_from(*index) {
                Ok(at) if at <= size => list.items.insert(at, *item),
                _ => {
                    let message = format!("Index: {index}, Size: {size}");
                    return Err(Fault::out_of_bounds(message));
                }
            }
            Value::Null
        }
        ("push", [item]) => {
            list.items.insert(0, *item);
            Value::Boolean(true)
        }
        ("addFirst", [item]) => {
            list.items.insert(0, *item);
            Value::Null
        }
        ("remove" | "removeAt", [Value::Integer(index)]) => {
            let at = at(index)?;
            list.items.remove(at)
        }
        ("pop", []) if size == 0 => return Err(no_element("Cannot pop() an empty List")),
        ("removeFirst" | "removeLast", []) if size == 0 => {
            return Err(Fault::bare("java.util.NoSuchElementException"));
        }
        ("pop" | "removeFirst", []) => list.items.remove(0),
        ("removeLast", []) => list.items.pop().unwrap_or(Value::Null),
        ("clear", []) => {
            list.items.clear();
            Value::Null
        }
        _ => return Ok(None),
    };
    list.changes = list.changes.wrapping_add(1);
    Ok(Some(result))
}

/// Whether a method that changes a list has these parameters.
fn accepts(host: &dyn Host, name: &str, args: &[Value]) -> bool {
    let is_collection = |value: &Value| value.is(host.heap(), Class::Collection);
    match (name, args) {
        ("add" | "leftShift" | "removeElement" | "push" | "addFirst" | "addLast", [_]) => true,
        ("remove", [item]) => {
            !matches!(item, Value::Byte(_) | Value::Short(_) | Value::Character(_))
        }
        ("add" | "set", [Value::Integer(_), _]) => true,
        ("addAll", [added] | [Value::Integer(_), added]) => is_collection(added),
        ("removeAt", [Value::Integer(_)]) | ("reverse", [_]) => true,
        ("swap", [Value::Integer(_), Value::Integer(_)]) => true,
        ("removeAll" | "retainAll", [arg]) => is_collection(arg) || is_closure(host, *arg),
        ("removeIf", [arg]) => is_closure(host, *arg),
        ("clear" | "pop" | "removeFirst" | "removeLast", []) => true,
        _ => false,
    }
}

/// Whether `removeAll`, `retainAll` or `removeIf` removes an item.
fn removes(host: &mut dyn Host, name: &str, filter: Value, item: Value) -> Result<bool> {
    let found = if is_closure(host, filter) {
        let result = host.call(filter, &[item])?;
        rustgroovy_runtime::is_true(host, result)?
    } else {
        contains(host, filter, item)?
    };
    Ok(found != (name == "retainAll"))
}

fn changed() -> Box<Fault> {
    Fault::bare("java.util.ConcurrentModificationException")
}

fn filter_list(host: &mut dyn Host, receiver: Value, name: &str, filter: Value) -> Result<Value> {
    let one_by_one = name == "retainAll" && is_closure(host, filter);
    let changes = |host: &dyn Host| match host.object(receiver) {
        Some(Object::List(list)) => (list.changes, list.items.len()),
        _ => (0, 0),
    };
    let mut expected = changes(host);
    let mut removed = Vec::new();
    let mut at = 0;
    let mut result = false;
    while at < expected.1 {
        let item = host
            .heap()
            .items(receiver)
            .map_or(Value::Null, |items| items[at]);
        host.keep(item);
        let remove = removes(host, name, filter, item)?;
        result |= remove;
        if !one_by_one {
            removed.push(remove);
            at += 1;
            continue;
        }
        if remove {
            if changes(host) != expected {
                return Err(changed());
            }
            if let Some(list) = host.heap_mut().list_mut(receiver) {
                list.items.remove(at);
                list.changes = list.changes.wrapping_add(1);
            }
            expected = changes(host);
        } else {
            at += 1;
            let now = changes(host);
            // Like the iterator of Java, notice a change before the next item.
            if at != now.1 && now.0 != expected.0 {
                return Err(changed());
            }
            if at == now.1 {
                break;
            }
        }
    }
    if !one_by_one {
        if changes(host) != expected {
            return Err(changed());
        }
        if result && let Some(list) = host.heap_mut().list_mut(receiver) {
            let mut removed = removed.into_iter();
            list.items.retain(|_| !removed.next().unwrap_or(false));
            list.changes = list.changes.wrapping_add(1);
        }
    }
    Ok(Value::Boolean(result))
}

/// Methods of sets and of the parts of maps.
fn call_set(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let view = match host.object(receiver) {
        Some(Object::View(view)) => Some(*view),
        _ => None,
    };
    let table = view.map_or(receiver, |view| view.map);
    Ok(Some(match (name, args) {
        ("clear", []) => {
            host.table_mut(table).clear();
            Value::Null
        }
        ("add" | "leftShift", [item]) if view.is_none() => {
            let added = map_get(host, receiver, *item)?.is_none();
            if added {
                map_put(host, receiver, *item, Value::Null)?;
            }
            if name == "add" {
                Value::Boolean(added)
            } else {
                receiver
            }
        }
        ("add" | "addAll", [_]) if view.is_some() => return Err(unsupported_operation()),
        ("addAll", [items]) if items.is(host.heap(), Class::Collection) => {
            let before = host.table(receiver).len();
            for item in items_of(host, *items)? {
                if map_get(host, receiver, item)?.is_none() {
                    map_put(host, receiver, item, Value::Null)?;
                }
            }
            Value::Boolean(host.table(receiver).len() > before)
        }
        ("remove", [item]) if view.is_none_or(|view| view.class == Class::KeySet) => {
            let before = host.table(table).len();
            map_remove(host, table, *item)?;
            Value::Boolean(host.table(table).len() < before)
        }
        ("remove", [item]) if view.is_some_and(|view| view.class == Class::Values) => {
            for id in ordered_ids(host, table) {
                let value = host.table(table).value(id).unwrap_or(Value::Null);
                let equal = match item {
                    Value::Null => value == Value::Null,
                    _ => java_equals(host, *item, value)?,
                };
                if equal {
                    host.table_mut(table).remove(id);
                    return Ok(Some(Value::Boolean(true)));
                }
            }
            Value::Boolean(false)
        }
        ("removeAll" | "retainAll" | "removeIf", [filter])
            if is_closure(host, *filter)
                || (name != "removeIf" && filter.is(host.heap(), Class::Collection)) =>
        {
            let items = kept_items(host, receiver)?;
            let ids = ordered_ids(host, table);
            let mut result = false;
            for (index, (item, id)) in items.iter().zip(&ids).enumerate() {
                let changes = host.table(table).changes();
                let remove = removes(host, name, *filter, *item)?;
                if host.table(table).changes() != changes && (remove || index + 1 < ids.len()) {
                    return Err(changed());
                }
                if remove {
                    host.table_mut(table).remove(*id);
                    result = true;
                }
            }
            Value::Boolean(result)
        }
        _ => return call_collection(host, receiver, name, args),
    }))
}

fn call_range(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    if let ("addAll", [items]) = (name, args)
        && items.is(host.heap(), Class::Collection)
        && items_of(host, *items)?.is_empty()
        && size(host, receiver)? > 0
    {
        return Ok(Some(Value::Boolean(false)));
    }
    let Some(Object::Range(range)) = host.object(receiver) else {
        return Ok(None);
    };
    Ok(Some(match (name, args) {
        ("get", [Value::Integer(n)]) if range.class == Class::IntRange => {
            let item = usize::try_from(*n).ok().and_then(|at| range.get(at));
            match item {
                Some(item) => item,
                None if *n < 0 => return host.unsupported("a negative index of a range"),
                None => {
                    let range = to_text(host, receiver)?.to_output();
                    let message = format!("Index: {n} too big for range: {range}");
                    return Err(Fault::out_of_bounds(message));
                }
            }
        }
        ("getFrom" | "getTo" | "isReverse", []) => {
            let name = match name {
                "getFrom" => "from",
                "getTo" => "to",
                _ => "reverse",
            };
            return range_property(host, receiver, name);
        }
        ("containsWithinBounds", [item])
            if range.class == Class::IntRange && item.is(host.heap(), Class::Number) =>
        {
            let Some((low, high, _)) = range.integers() else {
                return Ok(None);
            };
            let above = rustgroovy_runtime::compare(host, *item, Value::Integer(low))? >= 0;
            let below = rustgroovy_runtime::compare(host, *item, Value::Integer(high))? <= 0;
            Value::Boolean(above && below)
        }
        ("step", [Value::Integer(n)]) => {
            let items = every_nth(host, receiver, *n)?;
            host.list(items)
        }
        ("step", [Value::Integer(n), closure]) if is_closure(host, *closure) => {
            for item in every_nth(host, receiver, *n)? {
                host.call(*closure, &[item])?;
            }
            Value::Null
        }
        ("remove", [item])
            if !range.is_empty()
                && !matches!(
                    item,
                    Value::Integer(_) | Value::Short(_) | Value::Byte(_) | Value::Character(_)
                ) =>
        {
            match call_collection(host, receiver, "indexOf", args)? {
                Some(Value::Integer(0..)) => return Err(unsupported_operation()),
                _ => Value::Boolean(false),
            }
        }
        (
            "add" | "leftShift" | "remove" | "removeAt" | "addAll" | "set" | "clear" | "pop"
            | "push",
            _,
        ) if range.class == Class::IntRange && !range.is_empty() && accepts(host, name, args) => {
            return Err(unsupported_operation());
        }
        _ => return Ok(None),
    }))
}

/// The items of a range in steps. Counts from the end if `n` is negative.
fn every_nth(host: &mut dyn Host, range: Value, n: i32) -> Result<Vec<Value>> {
    let Some(Object::Range(object)) = host.object(range) else {
        return Ok(Vec::new());
    };
    if object.class == Class::EmptyRange || object.is_empty() {
        return host.unsupported("steps of an empty range");
    }
    if n == 0 {
        return Err(Fault::exception(
            "groovy.lang.GroovyRuntimeException",
            "Infinite loop detected due to step size of 0",
        ));
    }
    let mut items = kept_items(host, range)?;
    if n < 0 {
        items.reverse();
    }
    let n = n.unsigned_abs() as usize;
    Ok(items.into_iter().step_by(n).collect())
}

/// `range.name`
pub(crate) fn range_property(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
) -> Result<Option<Value>> {
    let Some(Object::Range(range)) = host.object(receiver) else {
        return Ok(None);
    };
    let (mut low, mut high) = (range.from, range.to);
    let descending = match range.class {
        Class::IntRange => match range.integers() {
            Some((low, high, descending)) if low <= high => {
                let (low, high) = (Value::Integer(low), Value::Integer(high));
                return Ok(match name {
                    "from" => Some(low),
                    "to" => Some(high),
                    "reverse" => Some(Value::Boolean(descending)),
                    _ => None,
                });
            }
            _ => return host.unsupported("the bounds of an empty range"),
        },
        Class::EmptyRange => false,
        _ => rustgroovy_runtime::compare(host, low, high)? > 0,
    };
    if descending {
        std::mem::swap(&mut low, &mut high);
    }
    Ok(match name {
        "from" => Some(low),
        "to" => Some(high),
        "reverse" => Some(Value::Boolean(descending)),
        _ => None,
    })
}

fn call_array(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    if let ("reverse", []) = (name, args)
        && let Some(Object::Array(array)) = host.object(receiver)
    {
        let mut array = array.clone();
        array.items.reverse();
        return Ok(Some(host.heap_mut().allocate(Object::Array(array))));
    }
    match name {
        "size" | "contains" => call_collection(host, receiver, name, args),
        _ => Ok(None),
    }
}

/// `-list`, `+list` and `~list`, which apply to every item.
pub(crate) fn each_item(
    host: &mut dyn Host,
    receiver: Value,
    operation: fn(&mut dyn Host, Value) -> Result<Value>,
) -> Result<Value> {
    let mut items = Vec::new();
    for item in kept_items(host, receiver)? {
        let item = match item.class(host.heap()) {
            Some(Class::ArrayList) => each_item(host, item, operation)?,
            _ => operation(host, item)?,
        };
        host.keep(item);
        items.push(item);
    }
    similar(host, receiver, items)
}
