//! Methods of lists, sets, ranges and other collections that are not about
//! going through the items.

use rustgroovy_runtime::{
    Class, Fault, Host, List, Object, Result, SubList, Value, changed, contains, equal, items_of,
    java_equals, map_get, map_put, map_remove, ordered_ids, to_text,
};

use crate::callback::{is_closure, kept_items};
use crate::immutable_copy;
use crate::index::{check_part, item};
use crate::iterate::{no_element, similar, unsupported_operation};

/// Fails for lists that cannot change.
pub(crate) fn check_mutable(host: &dyn Host, list: Value) -> Result<()> {
    match list.class(host.heap()) {
        Some(Class::ArrayList | Class::SubList) => Ok(()),
        Some(Class::EmptyRange | Class::GroupList | Class::ArraysList) => {
            host.unsupported("changing this list")
        }
        _ => Err(unsupported_operation()),
    }
}

/// Fails for a part of a list that has changed in the meantime.
pub(crate) fn check_current(host: &dyn Host, list: Value) -> Result<()> {
    match host.heap().is_outdated(list) {
        true => Err(changed()),
        false => Ok(()),
    }
}

/// The number of items of a list, also if it is outdated.
fn list_len(host: &dyn Host, list: Value) -> usize {
    match host.object(list) {
        Some(Object::SubList(part)) => part.len,
        _ => host.heap().items(list).map_or(0, <[Value]>::len),
    }
}

/// `list.subList(from, to)`
fn sub_list(host: &mut dyn Host, list: Value, from: i32, to: i32) -> Result<Option<Value>> {
    let object = match host.object(list) {
        Some(Object::List(whole)) if whole.class == Class::ArrayList => {
            let (from, to) = check_part(from.into(), to.into(), whole.items.len())?;
            Object::SubList(SubList {
                list,
                parent: None,
                from,
                len: to - from,
                changes: whole.changes,
            })
        }
        Some(Object::SubList(part)) => {
            let (from, to) = check_part(from.into(), to.into(), part.len)?;
            Object::SubList(SubList {
                parent: Some(list),
                from: part.from + from,
                len: to - from,
                ..*part
            })
        }
        Some(Object::List(whole)) if whole.class == Class::UnmodifiableList => {
            let (from, to) = check_part(from.into(), to.into(), whole.items.len())?;
            Object::List(List {
                items: whole.items[from..to].to_vec(),
                ..*whole
            })
        }
        _ => return Ok(None),
    };
    Ok(Some(host.heap_mut().allocate(object)))
}

/// Calls a method of a collection, or returns `None` if it is not implemented.
pub(crate) fn call(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    match host.object(receiver) {
        Some(Object::List(_) | Object::SubList(_)) => {
            if let Some(result) = change_list(host, receiver, name, args)? {
                return Ok(Some(result));
            }
            if let ("subList", [Value::Integer(from), Value::Integer(to)]) = (name, args) {
                return sub_list(host, receiver, *from, *to);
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
            if !matches!(
                host.object(receiver),
                Some(Object::List(_) | Object::SubList(_))
            ) {
                return Ok(None);
            }
            check_index(*n, list_len(host, receiver))?;
            item(host, receiver, *n)?
        }
        ("reverse", []) => {
            let mut items = items_of(host, receiver)?;
            items.reverse();
            host.list(items)
        }
        ("getFirst" | "getLast", []) => {
            check_current(host, receiver)?;
            let is_empty = match host.object(receiver) {
                Some(Object::Range(range)) => range.is_empty(),
                _ => list_len(host, receiver) == 0,
            };
            if is_empty {
                return Err(Fault::bare("java.util.NoSuchElementException"));
            }
            item(host, receiver, if name == "getFirst" { 0 } else { -1 })?
        }
        ("toListString", []) => {
            let text = to_text(host, receiver)?;
            host.string(text)
        }
        ("asImmutable", [])
            if matches!(
                receiver.class(host.heap()),
                Some(Class::ArrayList | Class::SubList)
            ) =>
        {
            immutable_copy(host, receiver)?
        }
        _ => return call_collection(host, receiver, name, args),
    }))
}

fn check_index(index: i32, size: usize) -> Result<usize> {
    match usize::try_from(index) {
        Ok(at) if at < size => Ok(at),
        _ => Err(Fault::out_of_bounds(format!(
            "Index {index} out of bounds for length {size}"
        ))),
    }
}

/// The place where an item is added.
fn check_place(index: i32, size: usize) -> Result<usize> {
    match usize::try_from(index) {
        Ok(at) if at <= size => Ok(at),
        _ => Err(Fault::out_of_bounds(format!(
            "Index: {index}, Size: {size}"
        ))),
    }
}

/// Methods of all collections and arrays.
fn call_collection(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let element = receiver.class(host.heap()).and_then(Class::element);
    Ok(Some(match (name, args) {
        ("size", []) => Value::Integer(size(host, receiver)? as i32),
        ("isEmpty", []) => Value::Boolean(size(host, receiver)? == 0),
        ("contains", [item]) if element.is_some() => {
            for other in kept_items(host, receiver)? {
                if equal(host, *item, other)? {
                    return Ok(Some(Value::Boolean(true)));
                }
            }
            Value::Boolean(false)
        }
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
            for (at, other) in kept_items(host, receiver)?.into_iter().enumerate() {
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
        Some(Object::SubList(part)) => {
            check_current(host, value)?;
            part.len
        }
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
    let class = receiver.class(host.heap());
    if !matches!(class, Some(Class::ArrayList | Class::SubList))
        && matches!(
            name,
            "addAll" | "remove" | "removeElement" | "removeAll" | "retainAll" | "removeIf"
        )
    {
        // Java only refuses these if they change something.
        return host.unsupported("changing this list");
    }
    check_mutable(host, receiver)?;
    let size = list_len(host, receiver);
    match (name, args) {
        ("addAll", [.., added]) => {
            let at = match args {
                [Value::Integer(at), _] => check_place(*at, size)?,
                _ => size,
            };
            let added = items_of(host, *added)?;
            let is_empty = added.is_empty();
            if is_empty && class == Some(Class::SubList) {
                return Ok(Some(Value::Boolean(false)));
            }
            check_current(host, receiver)?;
            host.heap_mut().splice(receiver, at..at, added);
            return Ok(Some(Value::Boolean(!is_empty)));
        }
        ("add", [Value::Integer(index), item]) => {
            let at = check_place(*index, size)?;
            check_current(host, receiver)?;
            host.heap_mut().splice(receiver, at..at, vec![*item]);
            return Ok(Some(Value::Null));
        }
        ("set", [Value::Integer(index), item]) => {
            let at = check_index(*index, size)?;
            check_current(host, receiver)?;
            let items = host.heap_mut().items_mut(receiver).unwrap_or_default();
            return Ok(Some(std::mem::replace(&mut items[at], *item)));
        }
        ("remove" | "removeAt", [Value::Integer(index)]) => {
            let at = check_index(*index, size)?;
            check_current(host, receiver)?;
            return Ok(Some(remove_item(host, receiver, at)));
        }
        ("swap", [Value::Integer(a), Value::Integer(b)]) => {
            let a = check_index(*a, size)?;
            check_current(host, receiver)?;
            let b = check_index(*b, size)?;
            let items = host.heap_mut().items_mut(receiver).unwrap_or_default();
            items.swap(a, b);
            return Ok(Some(receiver));
        }
        _ => check_current(host, receiver)?,
    }
    Ok(Some(match (name, args) {
        ("removeAll" | "retainAll" | "removeIf", [arg]) => filter_list(host, receiver, name, *arg)?,
        ("remove" | "removeElement", [item]) => {
            let found = call_collection(host, receiver, "indexOf", &[*item])?;
            let Some(Value::Integer(at @ 0..)) = found else {
                return Ok(Some(Value::Boolean(false)));
            };
            remove_item(host, receiver, at as usize);
            Value::Boolean(true)
        }
        ("add" | "leftShift" | "addLast", [item]) => {
            match class {
                Some(Class::ArrayList) => host.heap_mut().push(receiver, *item),
                _ => host.heap_mut().splice(receiver, size..size, vec![*item]),
            }
            match name {
                "add" => Value::Boolean(true),
                "leftShift" => receiver,
                _ => Value::Null,
            }
        }
        ("reverse", [_]) => {
            let items = host.heap_mut().items_mut(receiver);
            items.unwrap_or_default().reverse();
            receiver
        }
        ("push" | "addFirst", [item]) => {
            host.heap_mut().splice(receiver, 0..0, vec![*item]);
            match name {
                "push" => Value::Boolean(true),
                _ => Value::Null,
            }
        }
        ("pop", []) if size == 0 => return Err(no_element("Cannot pop() an empty List")),
        ("removeFirst" | "removeLast", []) if size == 0 => {
            return Err(Fault::bare("java.util.NoSuchElementException"));
        }
        ("pop" | "removeFirst", []) => remove_item(host, receiver, 0),
        ("removeLast", []) => remove_item(host, receiver, size - 1),
        ("clear", []) => {
            host.heap_mut().splice(receiver, 0..size, Vec::new());
            Value::Null
        }
        _ => return Ok(None),
    }))
}

fn remove_item(host: &mut dyn Host, list: Value, at: usize) -> Value {
    let item = host
        .heap()
        .items(list)
        .map_or(Value::Null, |items| items[at]);
    host.heap_mut().splice(list, at..at + 1, Vec::new());
    item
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
        ("addAll", [added] | [Value::Integer(_), added]) => {
            is_collection(added) || added.is(host.heap(), Class::ObjectArray)
        }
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

fn filter_list(host: &mut dyn Host, receiver: Value, name: &str, filter: Value) -> Result<Value> {
    let one_by_one = name == "retainAll" && is_closure(host, filter);
    let changes = |host: &dyn Host| {
        let changes = host.heap().list_changes(receiver);
        (changes, list_len(host, receiver))
    };
    let (list, from) = match host.object(receiver) {
        Some(Object::SubList(part)) => (part.list, part.from),
        _ => (receiver, 0),
    };
    let mut expected = changes(host);
    let mut removed = Vec::new();
    let mut at = 0;
    let mut result = false;
    while at < expected.1 {
        // The filter may have changed the list, which Java only notices later.
        let items = host.heap().items(list).unwrap_or_default();
        let item = items.get(from + at).copied().unwrap_or(Value::Null);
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
            remove_item(host, receiver, at);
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
        if result {
            let mut items = items_of(host, receiver)?;
            let mut removed = removed.into_iter();
            items.retain(|_| !removed.next().unwrap_or(false));
            host.heap_mut().splice(receiver, 0..expected.1, items);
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
    if table.class(host.heap()) == Some(Class::UnmodifiableMap) {
        match name {
            "clear" | "add" | "addAll" | "remove" => return Err(unsupported_operation()),
            "removeAll" | "retainAll" | "removeIf" => {
                return host.unsupported("removing entries of an immutable map");
            }
            _ => {}
        }
    }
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
        ("addAll", [items])
            if items.is(host.heap(), Class::Collection)
                || items.is(host.heap(), Class::ObjectArray) =>
        {
            let before = host.table(receiver).len();
            for item in kept_items(host, *items)? {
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
            let size = host.table(table).len();
            // Java searches the smaller collection of the two. Only a sorted map
            // finds other keys than the collection would.
            if name == "removeAll"
                && view.is_some_and(|view| view.class == Class::KeySet)
                && host.table(table).sorted_ids().is_some()
                && filter.is(host.heap(), Class::Collection)
            {
                let keys = kept_items(host, *filter)?;
                if size > keys.len() {
                    for key in keys {
                        map_remove(host, table, key)?;
                    }
                    return Ok(Some(Value::Boolean(host.table(table).len() < size)));
                }
            }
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
        // Groovy has another kind of empty range here.
        "getIndices" if size(host, receiver)? == 0 => Ok(None),
        "size" | "contains" | "getIndices" => call_collection(host, receiver, name, args),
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
