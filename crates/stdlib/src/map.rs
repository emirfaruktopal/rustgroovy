//! Methods of maps and their entries.

use rustgroovy_runtime::{
    Class, Fault, Host, Object, Result, Table, Value, equal, find_key, is_true, items_of,
    java_equals, map_get, map_put, map_remove, ordered_ids, to_text,
};

use crate::callback::{entry_parts, is_closure, kept_items, max_params};
use crate::immutable_copy;
use crate::iterate::{copy_entry, new_map, similar_map, unsupported_operation};
use crate::sort::sorted_pairs;

/// What `map.get(key)` returns. This can call the closure for missing values.
pub(crate) fn get(host: &mut dyn Host, map: Value, key: Value) -> Result<Value> {
    if let Some(value) = map_get(host, map, key)? {
        return Ok(value);
    }
    let Some(Object::MapWithDefault { default, .. }) = host.object(map) else {
        return Ok(Value::Null);
    };
    let default = *default;
    let value = host.call(default, &[key])?;
    host.keep(value);
    map_put(host, map, key, value)?;
    Ok(value)
}

/// The key that `map[key]` uses: a `GString` turns into a `String`.
pub(crate) fn index_key(host: &mut dyn Host, key: Value) -> Result<Value> {
    if key.is(host.heap(), Class::GString) {
        let text = to_text(host, key)?;
        let key = host.string(text);
        host.keep(key);
        return Ok(key);
    }
    Ok(key)
}

/// A view of a part of a map.
fn view(host: &mut dyn Host, map: Value, class: Class) -> Value {
    let map = match host.object(map) {
        Some(Object::MapWithDefault { map, .. }) => *map,
        _ => map,
    };
    host.heap_mut()
        .allocate(Object::View(rustgroovy_runtime::View { map, class }))
}

/// Adds all entries of a map to another one.
pub(crate) fn put_all(host: &mut dyn Host, map: Value, entries: Value) -> Result<()> {
    let entries = kept_items(host, entries)?;
    host.table_mut(map).reserve_like_java(entries.len());
    for entry in entries {
        let (key, value) = entry_parts(host, entry);
        map_put(host, map, key, value)?;
    }
    Ok(())
}

/// The entries of the first map that are, or are not, in the second one.
fn common(host: &mut dyn Host, map: Value, other: Value, keep_common: bool) -> Result<Value> {
    let others = kept_items(host, other)?;
    let result = similar_map(host, map);
    for entry in kept_items(host, map)? {
        let mut found = false;
        for other in &others {
            found |= equal(host, entry, *other)?;
        }
        if found == keep_common {
            copy_entry(host, result, entry)?;
        }
    }
    Ok(result)
}

/// Calls a method of a map, or returns `None` if it is not implemented.
pub(crate) fn call(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let or_null = |value: Option<Value>| value.unwrap_or(Value::Null);
    let is_map = |host: &dyn Host, value: &Value| value.is(host.heap(), Class::Map);
    if receiver.class(host.heap()) == Some(Class::UnmodifiableMap)
        && matches!(
            name,
            "put"
                | "putAll"
                | "putIfAbsent"
                | "replace"
                | "replaceAll"
                | "remove"
                | "removeAll"
                | "retainAll"
                | "clear"
                | "leftShift"
                | "compute"
                | "computeIfAbsent"
                | "computeIfPresent"
                | "merge"
        )
    {
        if matches!(name, "removeAll" | "retainAll") {
            // These only fail if they remove something.
            return host.unsupported("removing entries of an immutable map");
        }
        return Err(unsupported_operation());
    }
    Ok(Some(match (name, args) {
        ("asImmutable", []) if receiver.class(host.heap()) == Some(Class::UnmodifiableMap) => {
            receiver
        }
        ("asImmutable", []) if receiver.class(host.heap()) == Some(Class::LinkedHashMap) => {
            immutable_copy(host, receiver)?
        }
        ("size", []) => Value::Integer(host.table(receiver).len() as i32),
        ("isEmpty", []) => Value::Boolean(host.table(receiver).is_empty()),
        ("get", [key]) => get(host, receiver, *key)?,
        ("get", [key, default]) => match map_get(host, receiver, *key)? {
            Some(value) => value,
            None => {
                map_put(host, receiver, *key, *default)?;
                *default
            }
        },
        ("getOrDefault", [key, default]) => {
            if matches!(host.object(receiver), Some(Object::MapWithDefault { .. })) {
                // The closure provides a value, so that the argument is not used
                // unless the closure returns null.
                let value = get(host, receiver, *key)?;
                if value == Value::Null {
                    return host.unsupported("a default value of null here");
                }
                value
            } else {
                map_get(host, receiver, *key)?.unwrap_or(*default)
            }
        }
        ("containsKey", [key]) => Value::Boolean(find_key(host, receiver, *key)?.is_some()),
        ("containsValue", [value]) => {
            let mut found = false;
            for id in ordered_ids(host, receiver) {
                let other = or_null(host.table(receiver).value(id));
                found |= match value {
                    Value::Null => other == Value::Null,
                    _ => java_equals(host, *value, other)?,
                };
            }
            Value::Boolean(found)
        }
        ("put", [key, value]) => or_null(map_put(host, receiver, *key, *value)?),
        ("putAll", [entries]) if is_map(host, entries) => {
            put_all(host, receiver, *entries)?;
            Value::Null
        }
        ("putIfAbsent", [key, value]) => match map_get(host, receiver, *key)? {
            Some(old) if old != Value::Null => old,
            _ => {
                map_put(host, receiver, *key, *value)?;
                Value::Null
            }
        },
        ("replace", [key, value]) if find_key(host, receiver, *key)?.is_some() => {
            or_null(map_put(host, receiver, *key, *value)?)
        }
        ("replace", [_, _]) => Value::Null,
        ("remove", [key]) => or_null(map_remove(host, receiver, *key)?),
        ("clear", []) => {
            host.table_mut(receiver).clear();
            Value::Null
        }
        ("keySet", []) => view(host, receiver, Class::KeySet),
        ("values", []) => view(host, receiver, Class::Values),
        ("entrySet", []) => view(host, receiver, Class::EntrySet),
        ("plus", [other]) if is_map(host, other) => {
            let map = match receiver.class(host.heap()) {
                Some(Class::HashMap) => {
                    let map = host.heap_mut().map(Class::HashMap, Table::default());
                    host.keep(map);
                    map
                }
                _ => similar_map(host, receiver),
            };
            let entries = kept_items(host, receiver)?;
            host.table_mut(map).reserve_like_java(entries.len());
            for entry in entries {
                copy_entry(host, map, entry)?;
            }
            put_all(host, map, *other)?;
            map
        }
        ("minus", [other]) if is_map(host, other) => common(host, receiver, *other, false)?,
        ("intersect", [other]) if is_map(host, other) => common(host, receiver, *other, true)?,
        ("leftShift", [other]) if is_map(host, other) => {
            put_all(host, receiver, *other)?;
            receiver
        }
        ("leftShift", [entry]) if entry.is(host.heap(), Class::Entry) => {
            let (key, value) = entry_parts(host, *entry);
            map_put(host, receiver, key, value)?;
            receiver
        }
        ("subMap", [keys]) | ("subMap", [keys, _])
            if keys.is(host.heap(), Class::Collection) && args.len() == 1 =>
        {
            let map = new_map(host);
            for key in kept_items(host, *keys)? {
                if let Some(value) = map_get(host, receiver, key)? {
                    map_put(host, map, key, value)?;
                }
            }
            map
        }
        ("sort" | "toSorted", []) => {
            if name == "sort" {
                return sorted_map(host, receiver).map(Some);
            }
            let entries = kept_items(host, receiver)?;
            if receiver.class(host.heap()) == Some(Class::TreeMap) {
                let map = new_map(host);
                for entry in entries {
                    copy_entry(host, map, entry)?;
                }
                return Ok(Some(map));
            }
            let by_value = entries.iter().map(|e| (entry_parts(host, *e).1, *e));
            let by_value = by_value.collect();
            let entries = sorted_pairs(host, None, by_value)?;
            let map = new_map(host);
            for entry in entries {
                copy_entry(host, map, entry)?;
            }
            map
        }
        ("withDefault", [closure]) if is_closure(host, *closure) => {
            let map = match host.object(receiver) {
                Some(Object::MapWithDefault { .. }) => {
                    return host.unsupported("a default value for a map that already has one");
                }
                _ => receiver,
            };
            let default = *closure;
            host.heap_mut()
                .allocate(Object::MapWithDefault { map, default })
        }
        ("computeIfAbsent" | "computeIfPresent" | "compute", [key, closure])
            if is_closure(host, *closure) =>
        {
            return compute(host, receiver, name, *key, *closure).map(Some);
        }
        ("merge", [key, value, closure]) if is_closure(host, *closure) => {
            if *value == Value::Null {
                return host.unsupported("merging null into a map");
            }
            let old = or_null(map_get(host, receiver, *key)?);
            let new = match old {
                Value::Null => *value,
                _ => host.call(*closure, &[old, *value])?,
            };
            store_computed(host, receiver, *key, new)?;
            new
        }
        ("forEach", [closure]) if is_closure(host, *closure) => {
            let both = max_params(host, *closure) == 2;
            if !both {
                return host.unsupported("Map.forEach with a closure without two parameters");
            }
            let changes = host.table(receiver).changes();
            for entry in kept_items(host, receiver)? {
                let (key, value) = entry_parts(host, entry);
                host.call(*closure, &[key, value])?;
            }
            if host.table(receiver).changes() != changes {
                return host.unsupported("changing a map during Map.forEach");
            }
            Value::Null
        }
        ("replaceAll", [closure]) if is_closure(host, *closure) => {
            for id in ordered_ids(host, receiver) {
                let table = host.table(receiver);
                let (key, value) = (or_null(table.key(id)), or_null(table.value(id)));
                let value = host.call(*closure, &[key, value])?;
                host.table_mut(receiver).set_value(id, value);
            }
            Value::Null
        }
        ("removeAll" | "retainAll", [closure]) if is_closure(host, *closure) => {
            let both = max_params(host, *closure) == 2;
            let mut result = false;
            let ids = ordered_ids(host, receiver);
            let entries = kept_items(host, receiver)?;
            for (index, (entry, id)) in entries.iter().zip(&ids).enumerate() {
                let changes = host.table(receiver).changes();
                let found = if both {
                    let (key, value) = entry_parts(host, *entry);
                    host.call(*closure, &[key, value])?
                } else {
                    host.call(*closure, &[*entry])?
                };
                let remove = is_true(host, found)? == (name == "removeAll");
                if host.table(receiver).changes() != changes && (remove || index + 1 < ids.len()) {
                    return Err(Box::new(Fault::Exception {
                        class: "java.util.ConcurrentModificationException",
                        message: None,
                    }));
                }
                if remove {
                    host.table_mut(receiver).remove(*id);
                    result = true;
                }
            }
            Value::Boolean(result)
        }
        ("toMapString", []) => {
            let text = to_text(host, receiver)?;
            host.string(text)
        }
        _ => return Ok(None),
    }))
}

/// `new TreeMap(map)`
pub(crate) fn sorted_map(host: &mut dyn Host, map: Value) -> Result<Value> {
    let mut entries = kept_items(host, map)?;
    let keys = entries.iter().map(|entry| entry_parts(host, *entry).0);
    let keys: Vec<_> = keys.collect();
    let class = keys.first().and_then(|key| key.class(host.heap()));
    // Adding keys in their order is much faster. The script could notice that
    // its own keys are compared in another order.
    if class.is_some_and(|class| class.extends(Class::Comparable))
        && keys
            .iter()
            .all(|key| key.class(host.heap()) == class && key.as_instance(host.heap()).is_none())
    {
        entries = sorted_pairs(host, None, keys.into_iter().zip(entries).collect())?;
    }
    let sorted = host.heap_mut().map(Class::TreeMap, Table::sorted());
    host.keep(sorted);
    for entry in entries {
        let (key, value) = entry_parts(host, entry);
        map_put(host, sorted, key, value)?;
    }
    Ok(sorted)
}

/// Stores the result of `compute` and similar methods, where null removes the
/// key.
fn store_computed(host: &mut dyn Host, map: Value, key: Value, value: Value) -> Result<()> {
    host.keep(value);
    if value == Value::Null {
        map_remove(host, map, key)?;
    } else {
        map_put(host, map, key, value)?;
    }
    Ok(())
}

fn compute(
    host: &mut dyn Host,
    map: Value,
    name: &str,
    key: Value,
    closure: Value,
) -> Result<Value> {
    let old = map_get(host, map, key)?.unwrap_or(Value::Null);
    let args = [key, old];
    let args = match (name, old) {
        ("computeIfAbsent", Value::Null) => &args[..1],
        ("computeIfAbsent", _) => return Ok(old),
        ("computeIfPresent", Value::Null) => return Ok(Value::Null),
        _ => &args[..],
    };
    let changes = host.table(map).changes();
    let new = host.call(closure, args)?;
    if host.table(map).changes() != changes {
        return host.unsupported("changing a map while a value for it is computed");
    }
    if name != "computeIfAbsent" || new != Value::Null {
        store_computed(host, map, key, new)?;
    }
    Ok(new)
}

/// Calls a method of a map entry, or returns `None` if it is not implemented.
pub(crate) fn call_entry(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let (key, value) = entry_parts(host, receiver);
    Ok(Some(match (name, args) {
        ("getKey", []) => key,
        ("getValue", []) => value,
        ("setValue", [new]) => {
            set_entry_value(host, receiver, *new)?;
            value
        }
        _ => return Ok(None),
    }))
}

pub(crate) fn set_entry_value(host: &mut dyn Host, entry: Value, new: Value) -> Result<()> {
    let Some(Object::Entry(parts)) = host.object(entry) else {
        return Ok(());
    };
    let (map, id) = (parts.map, parts.id);
    if map.class(host.heap()) == Some(Class::UnmodifiableMap) {
        return Err(unsupported_operation());
    }
    if host.heap().table(map).is_some_and(|table| table.is_copy) {
        return host.unsupported("changing an entry of a Java map in a closure");
    }
    if let Some(Object::Entry(entry)) = host.heap_mut().object_mut(entry) {
        entry.value = new;
    }
    if let Some(table) = host.heap_mut().table_mut(map) {
        table.set_value(id, new);
    }
    Ok(())
}

/// Reads a property of every item of a collection.
pub fn property_of_items(host: &mut dyn Host, receiver: Value, name: &str) -> Result<Value> {
    host.check_stack()?;
    let result = host.new_list();
    for item in items_of(host, receiver)? {
        if item == Value::Null {
            continue;
        }
        host.keep(item);
        match host.property(item, name) {
            Ok(value) => host.heap_mut().push(result, value),
            Err(fault) => {
                let class = match host.object(receiver) {
                    Some(Object::Array(_)) => "java.util.Arrays$ArrayList",
                    _ => receiver.class(host.heap()).map_or("null", Class::name),
                };
                return Err(explain(host, *fault, class, item, name));
            }
        }
    }
    Ok(result)
}

/// Wraps the exception for a missing property of an item.
fn explain(host: &dyn Host, fault: Fault, class: &str, item: Value, name: &str) -> Box<Fault> {
    match fault {
        Fault::Exception {
            class: missing @ "groovy.lang.MissingPropertyException",
            message: Some(message),
        } if message.starts_with("No such property") => {
            let shown = rustgroovy_runtime::class_name(host, item);
            let solutions = message.find('\n').map_or("", |at| &message[at..]);
            let cause =
                format!("{missing}: No such property: {name} for class: {shown}{solutions}");
            let message =
                format!("Exception evaluating property '{name}' for {class}, Reason: {cause}");
            Fault::exception(missing, message)
        }
        Fault::Exception {
            class: missing @ "groovy.lang.MissingPropertyException",
            message: Some(message),
        } if message.starts_with("Cannot get write-only property") => {
            let message = format!(
                "Exception evaluating property '{name}' for {class}, Reason: {missing}: {message}"
            );
            Fault::exception(missing, message)
        }
        other => Box::new(other),
    }
}
