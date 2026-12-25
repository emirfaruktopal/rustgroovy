//! Methods that go through the items of a value.

use std::cmp::Ordering;

use rustgroovy_runtime::{
    Array, Class, Cursor, Fault, Host, List, Object, Operator, Result, Table, TextBuilder, Value,
    binary, cast, compare, compare_any, equal, is_case, is_true, items_of, java_hash, map_get,
    map_put, new_set, to_text, write_to,
};

use crate::callback::{Each, entry_parts, is_closure, kept_items, max_params, order};
use crate::index::is_backwards;
use crate::iterator;
use crate::list::check_current;
use crate::map::put_all;
use crate::sort::{sorted, unique};

/// The fault for an item of an empty collection.
pub(crate) fn no_element(message: impl Into<String>) -> Box<Fault> {
    Fault::exception("java.util.NoSuchElementException", message)
}

pub(crate) fn unsupported_operation() -> Box<Fault> {
    Fault::bare("java.lang.UnsupportedOperationException")
}

/// Whether the value has the keys of a `TreeMap` or a part of them.
fn is_sorted_set(host: &dyn Host, value: Value) -> bool {
    let class = value.class(host.heap());
    matches!(class, Some(Class::TreeSet | Class::TreeKeySet))
}

/// A collection of the same kind as `like` with these items.
pub(crate) fn similar(host: &mut dyn Host, like: Value, items: Vec<Value>) -> Result<Value> {
    if is_sorted_set(host, like) {
        return new_set(host, Class::TreeSet, &items);
    }
    if like.is(host.heap(), Class::Set) {
        return new_set(host, Class::LinkedHashSet, &items);
    }
    Ok(host.list(items))
}

/// The same, but an array for an array.
fn similar_or_array(host: &mut dyn Host, like: Value, items: Vec<Value>) -> Result<Value> {
    if let Some(Object::Array(array)) = host.object(like) {
        let class = array.class;
        return Ok(host
            .heap_mut()
            .allocate(Object::Array(Array { class, items })));
    }
    similar(host, like, items)
}

/// A `HashSet` whose order depends on this empty table.
fn hash_set(host: &mut dyn Host, table: Table, items: Vec<Value>) -> Result<Value> {
    let set = host.heap_mut().set(Class::HashSet, table);
    host.keep(set);
    for item in items {
        map_put(host, set, item, Value::Null)?;
    }
    Ok(set)
}

/// An empty map of the same kind as `like`. It is kept.
pub(crate) fn similar_map(host: &mut dyn Host, like: Value) -> Value {
    let class = match like.class(host.heap()) {
        Some(Class::TreeMap) => Class::TreeMap,
        _ => Class::LinkedHashMap,
    };
    let table = match class {
        Class::TreeMap => Table::sorted(),
        _ => Table::default(),
    };
    let map = host.heap_mut().map(class, table);
    host.keep(map);
    map
}

/// An empty `LinkedHashMap`. It is kept.
pub(crate) fn new_map(host: &mut dyn Host) -> Value {
    similar_map(host, Value::Null)
}

/// Copies an entry into a map that does not have the key. Unlike `map_put`,
/// this works for a sorted map if the keys arrive in order.
pub(crate) fn copy_entry(host: &mut dyn Host, map: Value, entry: Value) -> Result<()> {
    let (key, value) = entry_parts(host, entry);
    let hash = java_hash(host, key)?;
    host.table_mut(map).insert(hash, key, value);
    Ok(())
}

/// `a + b` for any values.
pub(crate) fn add(host: &mut dyn Host, a: Value, b: Value) -> Result<Value> {
    if a.is(host.heap(), Class::Number) && b.is(host.heap(), Class::Number) {
        return binary(host, Operator::Add, a, b);
    }
    host.invoke(a, "plus", &[b])
}

/// Adds an entry that a closure returned to a map.
fn add_entry(host: &mut dyn Host, map: Value, entry: Value) -> Result<()> {
    if entry == Value::Null {
        return Ok(());
    }
    if entry.is(host.heap(), Class::Map) {
        return put_all(host, map, entry);
    }
    let (key, value) = match host.object(entry) {
        Some(Object::Entry(_)) => entry_parts(host, entry),
        Some(Object::Array(array)) if array.class.is_primitive_array() => {
            return host.unsupported("an array of numbers as an entry");
        }
        Some(Object::List(_) | Object::SubList(_) | Object::Array(_)) => {
            let items = items_of(host, entry)?;
            let item = |at: usize| items.get(at).copied().unwrap_or(Value::Null);
            (item(0), item(1))
        }
        _ => {
            let key = host.invoke(entry, "getKey", &[])?;
            host.keep(key);
            (key, host.invoke(entry, "getValue", &[])?)
        }
    };
    map_put(host, map, key, value)?;
    Ok(())
}

fn count(n: usize) -> Value {
    Value::Integer(n as i32)
}

/// Whether the value is a collection, an array or a map.
fn is_container(host: &dyn Host, value: Value) -> bool {
    value.is(host.heap(), Class::Iterable)
        || value.is_array(host.heap())
        || value.is(host.heap(), Class::Map)
}

/// Calls a method on any value, or returns `None` if it is not implemented.
pub(crate) fn call(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    if receiver.is(host.heap(), Class::iterator())
        && let Some(value) = iterator::call(host, receiver, name, args)?
    {
        return Ok(Some(value));
    }
    let result = match args {
        [] => without_args(host, receiver, name)?,
        [closure] if is_closure(host, *closure) => with_closure(host, receiver, name, *closure)?,
        _ => None,
    };
    if result.is_some() {
        return Ok(result);
    }
    let is_map = receiver.is(host.heap(), Class::Map);
    let is_list = receiver.is(host.heap(), Class::List);
    Ok(Some(match (name, args) {
        ("inject", [start, closure]) if is_closure(host, *closure) => {
            inject(host, receiver, Some(*start), *closure)?
        }
        ("collect", [target, closure]) if is_closure(host, *closure) => {
            let mut each = Each::new(host, receiver, *closure)?;
            while let Some((_, result)) = each.step(host)? {
                add_to(host, *target, result)?;
            }
            *target
        }
        ("collectEntries", [target, closure])
            if is_closure(host, *closure) && target.is(host.heap(), Class::Map) =>
        {
            collect_entries(host, receiver, *target, *closure)?
        }
        ("findResult", [default, closure]) if is_closure(host, *closure) => {
            match find_result(host, receiver, *closure)? {
                Value::Null => *default,
                found => found,
            }
        }
        ("findIndexOf" | "findLastIndexOf" | "findIndexValues", [from, closure])
            if is_closure(host, *closure) =>
        {
            let Value::Integer(from) = *from else {
                return Ok(None);
            };
            find_index(host, receiver, name, from, *closure)?
        }
        ("groupBy", closures)
            if closures.len() > 1 && closures.iter().all(|arg| is_closure(host, *arg)) =>
        {
            group_by(host, receiver, closures)?
        }
        ("sum", [start]) if !is_map => sum(host, receiver, Some(*start), None)?,
        ("sum", [start, closure]) if !is_map && is_closure(host, *closure) => {
            sum(host, receiver, Some(*start), Some(*closure))?
        }
        ("count", [item]) if !is_map => {
            let mut found = 0;
            for other in kept_items(host, receiver)? {
                found += usize::from(equal(host, other, *item)?);
            }
            count(found)
        }
        ("join", [separator]) if !is_map && separator.is_text(host.heap()) => {
            join(host, receiver, *separator)?
        }
        ("grep", [filter]) => {
            let mut found = Vec::new();
            for item in kept_items(host, receiver)? {
                if item.is(host.heap(), Class::ObjectArray) && receiver.is_array(host.heap()) {
                    return host.unsupported("`grep` for an array of arrays");
                }
                if is_case(host, *filter, item)? {
                    found.push(item);
                }
            }
            similar(host, receiver, found)?
        }
        ("take" | "drop" | "takeRight" | "dropRight", [Value::Integer(n)]) => {
            let n = usize::try_from(*n).unwrap_or(0);
            check_current(host, receiver)?;
            let backwards =
                matches!(name, "takeRight" | "dropRight") && is_backwards(host, receiver)?;
            let cut = |items: &[Value]| {
                let n = n.min(items.len());
                match name {
                    "takeRight" if backwards => &items[..n],
                    "dropRight" if backwards => &items[n..],
                    "take" => &items[..n],
                    "drop" => &items[n..],
                    "takeRight" => &items[items.len() - n..],
                    _ => &items[..items.len() - n],
                }
                .to_vec()
            };
            let part = match host.heap().items(receiver) {
                Some(items) => cut(items),
                None if name == "take" => {
                    let mut cursor = Cursor::new(host, receiver)?;
                    let mut items = Vec::new();
                    while items.len() < n
                        && let Some(item) = cursor.next(host)?
                    {
                        host.keep(item);
                        items.push(item);
                    }
                    items
                }
                None => cut(&kept_items(host, receiver)?),
            };
            part_of(host, receiver, &part)?
        }
        ("withIndex" | "indexed", []) if !is_map => with_index(host, receiver, name, 0)?,
        ("withIndex" | "indexed", [Value::Integer(offset)]) if !is_map => {
            with_index(host, receiver, name, *offset)?
        }
        ("collate", [Value::Integer(size)]) if is_list => {
            collate(host, receiver, *size, *size, true)?
        }
        ("collate", [Value::Integer(size), Value::Boolean(keep)]) if is_list => {
            collate(host, receiver, *size, *size, *keep)?
        }
        ("collate", [Value::Integer(size), Value::Integer(step)]) if is_list => {
            collate(host, receiver, *size, *step, true)?
        }
        (
            "collate",
            [
                Value::Integer(size),
                Value::Integer(step),
                Value::Boolean(keep),
            ],
        ) if is_list => collate(host, receiver, *size, *step, *keep)?,
        ("sort", [Value::Boolean(mutate)]) if !is_map => sort(host, receiver, *mutate, None)?,
        ("sort", [Value::Boolean(mutate), closure]) if !is_map && is_closure(host, *closure) => {
            sort(host, receiver, *mutate, Some(*closure))?
        }
        ("unique", [Value::Boolean(mutate)]) => remove_duplicates(host, receiver, *mutate, None)?,
        ("unique", [Value::Boolean(mutate), closure]) if is_closure(host, *closure) => {
            remove_duplicates(host, receiver, *mutate, Some(*closure))?
        }
        ("intersect", [other]) if !is_map && other.is(host.heap(), Class::Iterable) => {
            let others = kept_items(host, *other)?;
            let mut items = kept_items(host, receiver)?;
            let mut kept = Vec::new();
            for item in items.drain(..) {
                if has_rank(host, &others, item)? {
                    kept.push(item);
                }
            }
            similar_or_array(host, receiver, kept)?
        }
        ("disjoint", [other]) if other.is(host.heap(), Class::Iterable) => {
            let others = kept_items(host, *other)?;
            for item in kept_items(host, receiver)? {
                if has_rank(host, &others, item)? {
                    return Ok(Some(Value::Boolean(false)));
                }
            }
            Value::Boolean(true)
        }
        ("plus", [other]) if receiver.class(host.heap()) == Some(Class::Tuple2) => {
            if other.is(host.heap(), Class::Iterable) && items_of(host, *other)?.is_empty() {
                return host.unsupported("adding nothing to a tuple");
            }
            return Err(unsupported_operation());
        }
        ("plus", [other]) if !is_map && is_container(host, receiver) => {
            let mut items = kept_items(host, receiver)?;
            let size = items.len();
            let element = receiver.class(host.heap()).and_then(Class::element);
            // Only an array takes the items of another one.
            let is_array = |class: Class| class.element().is_some() && !class.is_primitive_array();
            let joins = element.is_some() && other.class(host.heap()).is_some_and(is_array);
            if other.is(host.heap(), Class::Iterable) || joins {
                items.extend(items_of(host, *other)?);
            } else {
                items.push(*other);
            }
            if let Some(element) = element.filter(|element| *element != Class::Object) {
                for item in &mut items {
                    *item = cast(host, *item, element)?;
                    host.keep(*item);
                }
            }
            if receiver.class(host.heap()) == Some(Class::HashSet) {
                let mut table = Table::default();
                table.reserve_like_java(size);
                hash_set(host, table, items)?
            } else {
                similar_or_array(host, receiver, items)?
            }
        }
        ("minus", [other]) if !is_map && is_container(host, receiver) => {
            minus(host, receiver, *other)?
        }
        ("multiply", [times]) if !is_map && times.is(host.heap(), Class::Number) => {
            let times = rustgroovy_runtime::to_int(host.heap(), *times).unwrap_or(0);
            let Ok(times) = usize::try_from(times) else {
                return host.unsupported("multiplying a collection by a negative number");
            };
            let items = kept_items(host, receiver)?;
            if items.len().saturating_mul(times) > i32::MAX as usize {
                return host.unsupported("lists this long");
            }
            let items = items.repeat(times);
            similar_or_array(host, receiver, items)?
        }
        _ => return Ok(None),
    }))
}

/// The order that `<` and `>` see. For them, 0.0 equals -0.0, and NaN has none.
fn order_of(host: &mut dyn Host, a: Value, b: Value) -> Result<Option<Ordering>> {
    Ok(match (a, b) {
        (Value::Float(a), Value::Float(b)) => a.partial_cmp(&b),
        (Value::Double(a), Value::Double(b)) => a.partial_cmp(&b),
        _ => Some(compare(host, a, b)?.cmp(&0)),
    })
}

/// Whether one of the items has the same rank as this one when sorting.
fn has_rank(host: &mut dyn Host, items: &[Value], item: Value) -> Result<bool> {
    for other in items {
        if compare_any(host, item, *other)? == 0 {
            return Ok(true);
        }
    }
    Ok(false)
}

fn add_to(host: &mut dyn Host, target: Value, item: Value) -> Result<()> {
    if host.heap_mut().list_mut(target).is_some() {
        host.heap_mut().push(target, item);
        return Ok(());
    }
    host.keep(item);
    host.invoke(target, "add", &[item])?;
    Ok(())
}

fn without_args(host: &mut dyn Host, receiver: Value, name: &str) -> Result<Option<Value>> {
    let is_map = receiver.is(host.heap(), Class::Map);
    Ok(Some(match name {
        "collect" => {
            let items = items_of(host, receiver)?;
            host.list(items)
        }
        "toArray"
            if matches!(
                host.object(receiver),
                Some(Object::List(_) | Object::Set(_))
            ) =>
        {
            let items = kept_items(host, receiver)?;
            host.heap_mut().allocate(Object::Array(Array {
                class: Class::ObjectArray,
                items,
            }))
        }
        "toList" | "asList" if !is_map => {
            let items = items_of(host, receiver)?;
            host.list(items)
        }
        "toSet" if !is_map => {
            let items = kept_items(host, receiver)?;
            // The number of items decides about the order.
            let capacity = match receiver.is_text(host.heap()) {
                true => 16,
                false => items.len().max(1),
            };
            hash_set(host, Table::with_java_capacity(capacity), items)?
        }
        "size" if !is_map => count(items_of(host, receiver)?.len()),
        "any" | "every" | "find" | "findAll" | "grep" => {
            let items = kept_items(host, receiver)?;
            let mut arrays = items.iter().filter(|item| item.is_array(host.heap()));
            if name == "grep" && receiver.is_array(host.heap()) && arrays.next().is_some() {
                return host.unsupported("`grep` for an array of arrays");
            }
            let mut found = Vec::new();
            for item in &items {
                if is_true(host, *item)? {
                    found.push(*item);
                }
            }
            match name {
                "any" => Value::Boolean(!found.is_empty()),
                "every" => Value::Boolean(found.len() == items.len()),
                "find" => found.first().copied().unwrap_or(Value::Null),
                "findAll" if is_map => host.list(found),
                _ => similar(host, receiver, found)?,
            }
        }
        "collectEntries" if !is_map => {
            let map = new_map(host);
            for item in kept_items(host, receiver)? {
                add_entry(host, map, item)?;
            }
            map
        }
        "sum" if !is_map => sum(host, receiver, None, None)?,
        "min" | "max" if !is_map => {
            check_numbers(host, receiver, name)?;
            let mut best = Value::Null;
            for item in kept_items(host, receiver)? {
                if item == Value::Null {
                    continue;
                }
                let better = if name == "min" {
                    Ordering::Less
                } else {
                    Ordering::Greater
                };
                if best == Value::Null || order_of(host, item, best)? == Some(better) {
                    best = item;
                }
            }
            best
        }
        "average" if !is_map => average(host, receiver, None)?,
        "join" if !is_map => {
            let separator = host.string("");
            join(host, receiver, separator)?
        }
        "sort" if is_sorted_set(host, receiver) => receiver,
        "sort" if !is_map => sort(host, receiver, true, None)?,
        "toSorted" if !is_map => {
            let items = kept_items(host, receiver)?;
            if is_sorted_set(host, receiver) {
                return new_set(host, Class::LinkedHashSet, &items).map(Some);
            }
            let items = sorted(host, &items, None)?;
            match host.object(receiver) {
                Some(Object::Array(_)) => similar_or_array(host, receiver, items)?,
                _ => host.list(items),
            }
        }
        "unique" => remove_duplicates(host, receiver, true, None)?,
        "toUnique" => {
            let items = kept_items(host, receiver)?;
            // Groovy puts the items into a sorted set.
            let class = items.first().and_then(|item| item.class(host.heap()));
            let sortable = class.is_some_and(|class| class.extends(Class::Comparable));
            if !items.is_empty()
                && (!sortable || items.iter().any(|item| item.class(host.heap()) != class))
            {
                return host.unsupported("toUnique with these items");
            }
            let items = unique(host, &items, None)?;
            similar_or_array(host, receiver, items)?
        }
        "first" | "head" | "last" if !is_map => {
            check_current(host, receiver)?;
            let is_last = name == "last";
            let item = match (host.object(receiver), host.heap().items(receiver)) {
                (_, Some(items)) if is_last => items.last().copied(),
                (_, Some(items)) => items.first().copied(),
                (Some(Object::Range(range)), _) if is_last => {
                    range.len().checked_sub(1).and_then(|at| range.get(at))
                }
                _ if is_last => items_of(host, receiver)?.last().copied(),
                _ => Cursor::new(host, receiver)?.next(host)?,
            };
            if let Some(Object::Array(array)) = host.object(receiver)
                && item.is_none()
            {
                let of = match name {
                    "last" if !array.class.is_primitive_array() => " element from",
                    _ => " for",
                };
                let message = format!("Cannot access {name}(){of} an empty array");
                return Err(no_element(message));
            }
            let name = if name == "last" { "last" } else { "first" };
            let kind = match host.object(receiver) {
                Some(Object::List(_) | Object::SubList(_)) => "List",
                Some(Object::Range(_)) if item.is_none() => {
                    return host.unsupported("the first item of an empty range");
                }
                _ => "Iterable",
            };
            let message = format!("Cannot access {name}() element from an empty {kind}");
            item.ok_or_else(|| no_element(message))?
        }
        "tail" | "init" if !is_map => {
            let items = items_of(host, receiver)?;
            if items.is_empty() {
                if matches!(host.object(receiver), Some(Object::Array(_))) {
                    return host.unsupported("this method of an empty array");
                }
                let kind = if name == "tail" {
                    "iterable"
                } else {
                    "Iterable"
                };
                let message = format!("Cannot access {name}() for an empty {kind}");
                return Err(no_element(message));
            }
            let part = match name {
                "tail" => &items[1..],
                _ => &items[..items.len() - 1],
            };
            similar_or_array(host, receiver, part.to_vec())?
        }
        "flatten" if !is_map => {
            let mut flat = Vec::new();
            flatten(host, receiver, &mut flat)?;
            similar(host, receiver, flat)?
        }
        "transpose" if receiver.is(host.heap(), Class::List) => {
            let mut lists = Vec::new();
            for list in items_of(host, receiver)? {
                if !is_container(host, list) || list.is(host.heap(), Class::Map) {
                    return host.unsupported("transposing these values");
                }
                lists.push(items_of(host, list)?);
            }
            let length = lists.iter().map(Vec::len).min().unwrap_or(0);
            let rows = host.new_list();
            for at in 0..length {
                let row = lists.iter().map(|list| list[at]).collect();
                let row = host.list(row);
                host.heap_mut().push(rows, row);
            }
            rows
        }
        "combinations" if !is_map => {
            let combinations = combinations(host, receiver)?;
            let rows = host.new_list();
            for row in combinations {
                let row = host.list(row);
                host.heap_mut().push(rows, row);
            }
            rows
        }
        "withIndex" | "indexed" if !is_map => with_index(host, receiver, name, 0)?,
        _ => return Ok(None),
    }))
}

fn with_closure(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    closure: Value,
) -> Result<Option<Value>> {
    let is_map = receiver.is(host.heap(), Class::Map);
    let mut each = match name {
        "eachWithIndex" | "inject" | "sort" | "toSorted" | "unique" | "toUnique" | "groupBy"
        | "sum" | "average" | "collectEntries" | "reverseEach" | "combinations"
        | "eachCombination" | "findIndexOf" | "findLastIndexOf" | "findIndexValues"
        | "findResult" => {
            return with_closure_later(host, receiver, name, closure);
        }
        "each" | "collect" | "collectMany" | "find" | "findAll" | "findResults" | "any"
        | "every" | "count" | "countBy" | "min" | "max" | "split" | "takeWhile" | "dropWhile"
        | "grep" => Each::new(host, receiver, closure)?,
        "forEach" if !is_map => Each::new(host, receiver, closure)?,
        _ => return Ok(None),
    };
    Ok(Some(match name {
        "each" | "forEach" => {
            let kept = host.kept();
            while each.step(host)?.is_some() {
                host.release(kept);
            }
            if name == "each" {
                receiver
            } else {
                Value::Null
            }
        }
        "collect" => {
            let result = host.new_list();
            let kept = host.kept();
            while let Some((_, item)) = each.step(host)? {
                host.heap_mut().push(result, item);
                host.release(kept);
            }
            result
        }
        "collectMany" => {
            let result = host.new_list();
            while let Some((_, items)) = each.step(host)? {
                if !items.is(host.heap(), Class::Collection) {
                    return host.unsupported("collectMany with a closure that returns no list");
                }
                for item in items_of(host, items)? {
                    host.heap_mut().push(result, item);
                }
            }
            result
        }
        "find" => {
            while let Some((item, found)) = each.test(host)? {
                if found {
                    return Ok(Some(item));
                }
            }
            Value::Null
        }
        "findAll" | "grep" => {
            let mut found = Vec::new();
            while let Some((item, accepted)) = each.test(host)? {
                if accepted {
                    found.push(item);
                }
            }
            if name == "findAll" && each.entries {
                part_of(host, receiver, &found)?
            } else {
                similar(host, receiver, found)?
            }
        }
        "findResults" => {
            let result = host.new_list();
            while let Some((_, item)) = each.step(host)? {
                if item != Value::Null {
                    host.heap_mut().push(result, item);
                }
            }
            result
        }
        "any" | "every" => {
            let stop = name == "any";
            while let Some((_, accepted)) = each.test(host)? {
                if accepted == stop {
                    return Ok(Some(Value::Boolean(stop)));
                }
            }
            Value::Boolean(!stop)
        }
        "count" => {
            use Class::{PrimitiveDouble, PrimitiveInt, PrimitiveLong};
            let class = receiver.class(host.heap()).and_then(Class::element);
            let by_value = class.is_some_and(|class| {
                class.is_primitive()
                    && !matches!(class, PrimitiveInt | PrimitiveLong | PrimitiveDouble)
            });
            if by_value {
                // For these, Groovy counts the items that equal the closure.
                return Ok(Some(count(0)));
            }
            let mut found = 0;
            while let Some((_, accepted)) = each.test(host)? {
                found += usize::from(accepted);
            }
            count(found)
        }
        "countBy" => {
            let counts = new_map(host);
            while let Some((_, key)) = each.step(host)? {
                host.keep(key);
                let number = match map_get(host, counts, key)? {
                    Some(Value::Integer(n)) => n + 1,
                    _ => 1,
                };
                map_put(host, counts, key, Value::Integer(number))?;
            }
            counts
        }
        "min" | "max" => {
            check_numbers(host, receiver, name)?;
            let compares = max_params(host, closure) != 1;
            let mut best: Option<(Value, Value)> = None;
            while let Some(item) = each.next(host)? {
                host.keep(item);
                if compares {
                    let better = match best {
                        // Only `max` skips null.
                        _ if name == "max" && item == Value::Null => false,
                        None => true,
                        Some((other, _)) if name == "min" => order(host, closure, item, other)? < 0,
                        Some((other, _)) => order(host, closure, item, other)? > 0,
                    };
                    if better {
                        best = Some((item, Value::Null));
                    }
                    continue;
                }
                let key = host.call(closure, &[item])?;
                if matches!(item, Value::Double(_))
                    && receiver.is_array(host.heap())
                    && !key.is(host.heap(), Class::Number)
                {
                    return host.unsupported("this order of an array of numbers");
                }
                host.keep(key);
                let better = match best {
                    None => true,
                    Some((_, other)) => {
                        let (a, b) = if name == "min" {
                            (key, other)
                        } else {
                            (other, key)
                        };
                        order_of(host, a, b)? == Some(Ordering::Less)
                    }
                };
                if better {
                    best = Some((item, key));
                }
            }
            best.map_or(Value::Null, |(item, _)| item)
        }
        "split" => {
            let (mut accepted, mut rejected) = (Vec::new(), Vec::new());
            each.split = false;
            while let Some((item, fits)) = each.test(host)? {
                if fits {
                    accepted.push(item);
                } else {
                    rejected.push(item);
                }
            }
            let accepted = similar(host, receiver, accepted)?;
            let rejected = similar(host, receiver, rejected)?;
            host.list(vec![accepted, rejected])
        }
        "takeWhile" | "dropWhile" => {
            let mut taken = Vec::new();
            let mut rest = false;
            while let Some(item) = each.next(host)? {
                host.keep(item);
                if !rest {
                    let result = each.call(host, item)?;
                    rest = !is_true(host, result)?;
                }
                if rest != (name == "takeWhile") {
                    taken.push(item);
                } else if rest {
                    break;
                }
            }
            part_of(host, receiver, &taken)?
        }
        _ => return Ok(None),
    }))
}

fn with_closure_later(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    closure: Value,
) -> Result<Option<Value>> {
    let is_map = receiver.is(host.heap(), Class::Map);
    Ok(Some(match name {
        "eachWithIndex" => {
            let mut each = Each::new(host, receiver, closure)?;
            let params = max_params(host, closure);
            let split = each.entries && params == 3;
            let alone = each.entries && params != 2 && !split;
            let kept = host.kept();
            let mut index = 0;
            while let Some(item) = each.next(host)? {
                host.keep(item);
                let index_value = Value::Integer(index);
                if alone {
                    host.call(closure, &[item])?;
                } else if split {
                    let (key, value) = entry_parts(host, item);
                    host.call(closure, &[key, value, index_value])?;
                } else {
                    host.call(closure, &[item, index_value])?;
                }
                index += 1;
                host.release(kept);
            }
            receiver
        }
        "reverseEach" => {
            let each = Each::new(host, receiver, closure)?;
            for item in kept_items(host, receiver)?.into_iter().rev() {
                each.call(host, item)?;
            }
            receiver
        }
        "inject" => inject(host, receiver, None, closure)?,
        "collectEntries" => {
            let map = similar_map(host, receiver);
            collect_entries(host, receiver, map, closure)?
        }
        "findResult" => find_result(host, receiver, closure)?,
        "findIndexOf" | "findLastIndexOf" | "findIndexValues" => {
            find_index(host, receiver, name, 0, closure)?
        }
        "groupBy" => group_by(host, receiver, &[closure])?,
        "sum" if !is_map => sum(host, receiver, None, Some(closure))?,
        "average" if !is_map => average(host, receiver, Some(closure))?,
        "sort" if !is_map => {
            // By a closure, Groovy sorts a copy of an array.
            let is_copy = receiver.is_array(host.heap()) && closure.as_proxy(host.heap()).is_none();
            sort(host, receiver, !is_copy, Some(closure))?
        }
        "sort" if is_map && closure.as_proxy(host.heap()).is_some() => {
            // Groovy sorts the keys by the comparator then.
            return host.unsupported("sorting a map by a comparator");
        }
        "sort" | "toSorted" if is_map => {
            let items = kept_items(host, receiver)?;
            let items = sorted(host, &items, Some(closure))?;
            let map = new_map(host);
            for entry in items {
                copy_entry(host, map, entry)?;
            }
            map
        }
        "toSorted" => {
            let items = kept_items(host, receiver)?;
            let items = sorted(host, &items, Some(closure))?;
            match host.object(receiver) {
                Some(Object::Array(_)) => similar_or_array(host, receiver, items)?,
                _ => host.list(items),
            }
        }
        "unique" => remove_duplicates(host, receiver, true, Some(closure))?,
        "toUnique" if max_params(host, closure) == 1 => {
            let items = kept_items(host, receiver)?;
            if let Some(first) = items.first() {
                // Java compares the first item with itself.
                let a = host.call(closure, &[*first])?;
                host.keep(a);
                let b = host.call(closure, &[*first])?;
                compare_any(host, a, b)?;
            }
            let items = unique(host, &items, Some(closure))?;
            similar_or_array(host, receiver, items)?
        }
        "combinations" | "eachCombination" if !is_map => {
            let result = host.new_list();
            let kept = host.kept();
            for row in combinations(host, receiver)? {
                let row = host.list(row);
                let item = host.call(closure, &[row])?;
                host.heap_mut().push(result, item);
                host.release(kept);
            }
            if name == "combinations" {
                result
            } else {
                Value::Null
            }
        }
        _ => return Ok(None),
    }))
}

/// Some items of a collection or map, as a new one of the same kind.
fn part_of(host: &mut dyn Host, whole: Value, items: &[Value]) -> Result<Value> {
    if whole.is(host.heap(), Class::Map) {
        let map = similar_map(host, whole);
        for entry in items {
            copy_entry(host, map, *entry)?;
        }
        return Ok(map);
    }
    similar_or_array(host, whole, items.to_vec())
}

fn inject(
    host: &mut dyn Host,
    receiver: Value,
    start: Option<Value>,
    closure: Value,
) -> Result<Value> {
    let mut each = Each::new(host, receiver, closure)?;
    let split = each.entries && max_params(host, closure) == 3;
    let mut result = match start {
        Some(start) => start,
        None => {
            let kind = match host.object(receiver) {
                Some(Object::Array(array)) if !array.class.is_primitive_array() => "array",
                _ => "iterable",
            };
            each.next(host)?.ok_or_else(|| {
                no_element(format!(
                    "Cannot call inject() on an empty {kind} without passing an initial value."
                ))
            })?
        }
    };
    let kept = host.kept();
    host.keep(result);
    while let Some(item) = each.next(host)? {
        host.keep(item);
        result = if split {
            let (key, value) = entry_parts(host, item);
            host.call(closure, &[result, key, value])?
        } else {
            host.call(closure, &[result, item])?
        };
        host.release(kept);
        host.keep(result);
    }
    Ok(result)
}

fn collect_entries(
    host: &mut dyn Host,
    receiver: Value,
    map: Value,
    closure: Value,
) -> Result<Value> {
    let mut each = Each::new(host, receiver, closure)?;
    while let Some((_, entry)) = each.step(host)? {
        host.keep(entry);
        add_entry(host, map, entry)?;
    }
    Ok(map)
}

fn find_result(host: &mut dyn Host, receiver: Value, closure: Value) -> Result<Value> {
    let mut each = Each::new(host, receiver, closure)?;
    while let Some((_, result)) = each.step(host)? {
        if result != Value::Null {
            return Ok(result);
        }
    }
    Ok(Value::Null)
}

fn find_index(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    from: i32,
    closure: Value,
) -> Result<Value> {
    let mut each = Each::new(host, receiver, closure)?;
    let mut found: Vec<i32> = Vec::new();
    let mut index = 0;
    while let Some(item) = each.next(host)? {
        if index >= from {
            host.keep(item);
            // Unlike other methods, these always pass the entry of a map.
            let result = host.call(closure, &[item])?;
            if is_true(host, result)? {
                found.push(index);
                if name == "findIndexOf" {
                    break;
                }
            }
        }
        index += 1;
    }
    if name == "findIndexValues" {
        let indexes = found.iter().map(|n| Value::Long((*n).into())).collect();
        return Ok(host.list(indexes));
    }
    Ok(Value::Integer(found.last().copied().unwrap_or(-1)))
}

fn group_by(host: &mut dyn Host, receiver: Value, closures: &[Value]) -> Result<Value> {
    let is_map = receiver.is(host.heap(), Class::Map);
    let groups = new_map(host);
    let mut each = Each::new(host, receiver, closures[0])?;
    while let Some((item, key)) = each.step(host)? {
        host.keep(key);
        let group = match map_get(host, groups, key)? {
            Some(group) => group,
            None => {
                let group = match is_map {
                    true => similar_map(host, receiver),
                    false => host.list(Vec::new()),
                };
                host.keep(group);
                map_put(host, groups, key, group)?;
                group
            }
        };
        if is_map {
            copy_entry(host, group, item)?;
        } else {
            host.heap_mut().push(group, item);
        }
    }
    if closures.len() == 1 {
        return Ok(groups);
    }
    let result = new_map(host);
    for entry in kept_items(host, groups)? {
        let (key, group) = entry_parts(host, entry);
        let inner = group_by(host, group, &closures[1..])?;
        map_put(host, result, key, inner)?;
    }
    Ok(result)
}

fn sum(
    host: &mut dyn Host,
    receiver: Value,
    start: Option<Value>,
    closure: Option<Value>,
) -> Result<Value> {
    let mut each = Each::new(host, receiver, closure.unwrap_or(Value::Null))?;
    let kept = host.kept();
    let mut total = start;
    let element = receiver
        .class(host.heap())
        .filter(|class| class.is_primitive_array())
        .and_then(Class::element);
    if matches!(
        element,
        Some(
            Class::PrimitiveByte
                | Class::PrimitiveShort
                | Class::PrimitiveChar
                | Class::PrimitiveFloat
        )
    ) {
        return host.unsupported("the sum of an array of this type");
    }
    if let Some(element) = element {
        match closure {
            Some(_) => check_numbers(host, receiver, "sum")?,
            None => total = Some(cast(host, start.unwrap_or(Value::Integer(0)), element)?),
        }
    }
    while let Some(mut item) = each.next(host)? {
        if closure.is_some() {
            item = each.call(host, item)?;
            if let Some(element) = element {
                item = match (item, element) {
                    (Value::Null, Class::PrimitiveDouble) => Value::Double(f64::NAN),
                    _ => cast(host, item, element)?,
                };
            }
        }
        host.keep(item);
        let next = match total {
            Some(Value::Null) => return Err(null_object()),
            Some(total) => add(host, total, item)?,
            None => item,
        };
        host.release(kept);
        host.keep(next);
        total = Some(next);
    }
    Ok(total.unwrap_or(Value::Null))
}

/// Fails for an empty array of numbers like Groovy's methods for those.
fn check_numbers(host: &mut dyn Host, receiver: Value, name: &str) -> Result<()> {
    match host.object(receiver) {
        Some(Object::Array(array))
            if array.class.is_primitive_array() && array.items.is_empty() =>
        {
            Err(Fault::exception(
                "java.lang.UnsupportedOperationException",
                format!("Accessing {name}() is unsupported for an empty array"),
            ))
        }
        _ => Ok(()),
    }
}

/// What Java says when a sum is null.
fn null_object() -> Box<Fault> {
    Fault::null_pointer("Cannot invoke \"Object.getClass()\" because \"obj\" is null")
}

fn average(host: &mut dyn Host, receiver: Value, closure: Option<Value>) -> Result<Value> {
    let length = items_of(host, receiver)?.len();
    if length == 0 {
        return host.unsupported("the average of nothing");
    }
    let total = sum(host, receiver, None, closure)?;
    if total == Value::Null {
        return Err(null_object());
    }
    let length = count(length);
    let is_array = receiver.is_array(host.heap());
    let divisor = match length {
        Value::Integer(n) if closure.is_some() || !is_array => Value::Long(n.into()),
        _ => length,
    };
    host.invoke(total, "div", &[divisor])
}

fn join(host: &mut dyn Host, receiver: Value, separator: Value) -> Result<Value> {
    let separator = to_text(host, separator)?;
    let mut out = TextBuilder::new();
    for (index, item) in kept_items(host, receiver)?.into_iter().enumerate() {
        if index > 0 {
            out.push_text(&separator);
        }
        write_to(host, item, &mut out)?;
    }
    Ok(host.string(out.finish()))
}

/// Replaces the items of a list or array.
fn replace_items(host: &mut dyn Host, receiver: Value, new: Vec<Value>) -> Result<()> {
    crate::list::check_current(host, receiver)?;
    match host.heap_mut().object_mut(receiver) {
        Some(Object::List(list)) if list.class == Class::ArrayList => {
            list.items = new;
            list.changes = list.changes.wrapping_add(1);
        }
        Some(Object::SubList(part)) => {
            let len = part.len;
            host.heap_mut().splice(receiver, 0..len, new);
        }
        Some(Object::Array(array)) => array.items = new,
        Some(Object::Range(_) | Object::List(_)) => return Err(unsupported_operation()),
        _ => return host.unsupported("changing this collection"),
    }
    Ok(())
}

fn sort(
    host: &mut dyn Host,
    receiver: Value,
    mutate: bool,
    closure: Option<Value>,
) -> Result<Value> {
    let is_list = receiver.is(host.heap(), Class::List);
    let is_array = receiver.is_array(host.heap());
    if mutate && receiver.class(host.heap()) == Some(Class::ArraysList) {
        return host.unsupported("sorting this list");
    }
    let items = kept_items(host, receiver)?;
    let items = sorted(host, &items, closure)?;
    if mutate && matches!(host.object(receiver), Some(Object::Range(_))) {
        return match items.is_empty() {
            true => Ok(receiver),
            false => Err(unsupported_operation()),
        };
    }
    if mutate && (is_list || is_array) {
        if let Some(Object::SubList(_)) = host.object(receiver) {
            // Java replaces the items one by one, which does not count as a change.
            crate::list::check_current(host, receiver)?;
            let old = host.heap_mut().items_mut(receiver).unwrap_or_default();
            old.copy_from_slice(&items);
        } else {
            replace_items(host, receiver, items)?;
        }
        // For a comparator, this is the method of `java.util.List`.
        let by_comparator = closure.is_some_and(|closure| closure.as_proxy(host.heap()).is_some());
        return Ok(match is_list && by_comparator {
            true => Value::Null,
            false => receiver,
        });
    }
    if is_array {
        return similar_or_array(host, receiver, items);
    }
    Ok(host.list(items))
}

fn remove_duplicates(
    host: &mut dyn Host,
    receiver: Value,
    mutate: bool,
    closure: Option<Value>,
) -> Result<Value> {
    let items = kept_items(host, receiver)?;
    if mutate && closure.is_none() && items.len() <= 1 {
        return Ok(receiver);
    }
    if mutate && items.is_empty() && matches!(host.object(receiver), Some(Object::Range(_))) {
        return Err(Fault::exception(
            "java.lang.UnsupportedOperationException",
            "cannot add to Empty Ranges",
        ));
    }
    let found = unique(host, &items, closure)?;
    if !mutate {
        return Ok(host.list(found));
    }
    replace_items(host, receiver, found)?;
    Ok(receiver)
}

fn flatten(host: &mut dyn Host, value: Value, out: &mut Vec<Value>) -> Result<()> {
    host.check_stack()?;
    for item in items_of(host, value)? {
        if item.is(host.heap(), Class::Iterable) || item.is_array(host.heap()) {
            flatten(host, item, out)?;
        } else {
            out.push(item);
        }
    }
    Ok(())
}

fn with_index(host: &mut dyn Host, receiver: Value, name: &str, offset: i32) -> Result<Value> {
    let items = kept_items(host, receiver)?;
    if name == "indexed" {
        let map = new_map(host);
        for (index, item) in items.into_iter().enumerate() {
            let key = Value::Integer(offset.wrapping_add(index as i32));
            map_put(host, map, key, item)?;
        }
        return Ok(map);
    }
    let pairs = host.new_list();
    for (index, item) in items.into_iter().enumerate() {
        let index = Value::Integer(offset.wrapping_add(index as i32));
        let pair = host.heap_mut().allocate(Object::List(List {
            class: Class::Tuple2,
            items: vec![item, index],
            changes: 0,
        }));
        host.heap_mut().push(pairs, pair);
    }
    Ok(pairs)
}

fn collate(
    host: &mut dyn Host,
    receiver: Value,
    size: i32,
    step: i32,
    keep_rest: bool,
) -> Result<Value> {
    let items = items_of(host, receiver)?;
    let result = host.new_list();
    let Some(size) = usize::try_from(size).ok().filter(|size| *size > 0) else {
        let whole = match receiver.is(host.heap(), Class::List) {
            true => receiver,
            false => host.list(items),
        };
        host.heap_mut().push(result, whole);
        return Ok(result);
    };
    let Some(step) = usize::try_from(step).ok().filter(|step| *step > 0) else {
        return host.unsupported("collate with a step below 1");
    };
    for start in (0..items.len()).step_by(step) {
        if !keep_rest && start + size > items.len() {
            break;
        }
        let part = items[start..(start + size).min(items.len())].to_vec();
        let part = host.list(part);
        host.heap_mut().push(result, part);
    }
    Ok(result)
}

/// All ways to take one item of each list. The first list changes fastest.
fn combinations(host: &mut dyn Host, receiver: Value) -> Result<Vec<Vec<Value>>> {
    let mut lists = Vec::new();
    let mut total = 1_usize;
    for list in kept_items(host, receiver)? {
        let items = if list == Value::Null {
            Vec::new()
        } else if is_container(host, list) || list.is_text(host.heap()) {
            kept_items(host, list)?
        } else {
            vec![list]
        };
        total = total.saturating_mul(items.len());
        lists.push(items);
    }
    if total > 10_000_000 {
        return host.unsupported("this many combinations");
    }
    let rows = (0..total).map(|mut number| {
        let mut row = Vec::with_capacity(lists.len());
        for list in &lists {
            row.push(list[number % list.len()]);
            number /= list.len();
        }
        row
    });
    Ok(if lists.is_empty() {
        Vec::new()
    } else {
        rows.collect()
    })
}

fn minus(host: &mut dyn Host, receiver: Value, other: Value) -> Result<Value> {
    let items = kept_items(host, receiver)?;
    let from_array = receiver.is(host.heap(), Class::ObjectArray);
    let many = other.is(host.heap(), Class::Iterable)
        || (from_array && other.is(host.heap(), Class::ObjectArray));
    let removed = match (other, many) {
        (Value::Null, _) if !from_array => vec![Value::Null],
        (_, true) => kept_items(host, other)?,
        _ => vec![other],
    };
    let first = items.first().copied().unwrap_or(Value::Null);
    let class = first.class(host.heap());
    let sortable = many
        && !receiver.is(host.heap(), Class::Set)
        && first.is(host.heap(), Class::Comparable)
        && items
            .iter()
            .chain(&removed)
            .all(|item| item.class(host.heap()) == class);
    let mut rest = Vec::new();
    for item in items {
        let found = if sortable {
            has_rank(host, &removed, item)?
        } else {
            let mut found = false;
            for other in &removed {
                if equal(host, item, *other)? {
                    found = true;
                    break;
                }
            }
            found
        };
        if !found {
            rest.push(item);
        }
    }
    similar_or_array(host, receiver, rest)
}
