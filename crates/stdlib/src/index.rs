//! `a[b]` and `a[b] = c` for everything but maps.

use rustgroovy_runtime::{
    Class, Fault, Host, Object, Range, Result, Text, Value, cast, items_of, to_int, to_text,
};

use crate::callback::kept_items;
use crate::list::range_property;
use crate::string;

fn negative_index(index: i32, size: usize) -> Box<Fault> {
    Fault::exception(
        "java.lang.ArrayIndexOutOfBoundsException",
        format!("Negative array index [{index}] too large for array size {size}"),
    )
}

/// The place of an index that counts from the end if it is negative.
fn place(index: i32, size: usize) -> Result<usize> {
    let from_start = if index < 0 {
        i64::from(index) + size as i64
    } else {
        index.into()
    };
    usize::try_from(from_start).map_err(|_| negative_index(index, size))
}

/// The part of a list or text with `size` items that a range stands for: its
/// start, its end, and whether it is reversed.
fn borders(host: &dyn Host, range: &Range, size: usize) -> Result<(i64, i64, bool)> {
    let heap = host.heap();
    let bounds = to_int(heap, range.from).zip(to_int(heap, range.to));
    let Some((from, to)) = bounds else {
        return host.unsupported("a range of other values than numbers as an index");
    };
    if range.class == Class::EmptyRange {
        let at = place(from, size)? as i64;
        return Ok((at, at, false));
    }
    let absolute = |at: i32| i64::from(at) + if at < 0 { size as i64 } else { 0 };
    let (from, to) = (absolute(from), absolute(to));
    let (skip_from, skip_to) = (i64::from(range.exclude_from), i64::from(range.exclude_to));
    Ok(if from > to {
        (to + skip_to, from + 1 - skip_from, true)
    } else {
        (from + skip_from, to + 1 - skip_to, false)
    })
}

/// Checks the bounds of a part of a list like Java.
fn check_part(from: i64, to: i64, size: usize) -> Result<(usize, usize)> {
    if from < 0 {
        return Err(Fault::out_of_bounds(format!("fromIndex = {from}")));
    }
    if to > size as i64 {
        return Err(Fault::out_of_bounds(format!("toIndex = {to}")));
    }
    if from > to {
        let message = format!("fromIndex({from}) > toIndex({to})");
        return Err(Fault::illegal_argument(message));
    }
    Ok((from as usize, to as usize))
}

fn as_range(host: &dyn Host, value: Value) -> Option<Range> {
    match host.object(value) {
        Some(Object::Range(range)) => Some(range.clone()),
        _ => None,
    }
}

/// `text[index]`
pub(crate) fn of_text(host: &mut dyn Host, text: &Text, index: Value) -> Result<Option<Value>> {
    if let Value::Integer(_) | Value::Short(_) | Value::Byte(_) = index {
        let n = to_int(host.heap(), index).unwrap_or(0);
        let at = place(n, text.len())? as i64;
        let part = string::substring(text, at, at + 1)?;
        return Ok(Some(host.string(part)));
    }
    if let Some(range) = as_range(host, index) {
        if range.class == Class::EmptyRange {
            return Ok(Some(host.string("")));
        }
        let (from, to, reverse) = borders(host, &range, text.len())?;
        let part = string::substring(text, from, to)?;
        let part = if reverse {
            string::reversed(&part)?
        } else {
            part
        };
        return Ok(Some(host.string(part)));
    }
    if !index.is(host.heap(), Class::Collection) {
        return Ok(None);
    }
    let mut out = rustgroovy_runtime::TextBuilder::new();
    for index in items_of(host, index)? {
        let Some(part) = of_text(host, text, index)? else {
            return host.unsupported("this index of a string");
        };
        out.push_text(&to_text(host, part)?);
    }
    Ok(Some(host.string(out.finish())))
}

/// `receiver[index]`, or `None` if Groovy has no such method.
pub(crate) fn get(host: &mut dyn Host, receiver: Value, index: Value) -> Result<Option<Value>> {
    let heap = host.heap();
    if receiver.is_text(heap) || matches!(heap.object(receiver), Some(Object::Buffer(_))) {
        let text = to_text(host, receiver)?;
        return of_text(host, &text, index);
    }
    if receiver.is(heap, Class::Matcher) {
        return of_matcher(host, receiver, index);
    }
    let is_list = receiver.is(heap, Class::List) || receiver.is(heap, Class::ObjectArray);
    if !is_list && !receiver.is(heap, Class::Iterable) {
        return Ok(None);
    }
    let is_int = matches!(index, Value::Integer(_) | Value::Short(_) | Value::Byte(_));
    if is_int || (is_list && index.is(heap, Class::Number)) {
        let n = to_int(heap, index).unwrap_or(0);
        return item(host, receiver, n).map(Some);
    }
    if !is_list || !index.is(heap, Class::Collection) {
        return Ok(None);
    }
    let items = items_of(host, receiver)?;
    let backwards = is_backwards(host, receiver)?;
    if let Some(range) = as_range(host, index) {
        let (_, to, _) = borders(host, &range, items.len())?;
        if to > items.len() as i64
            && matches!(
                receiver.class(host.heap()),
                Some(Class::ObjectRange | Class::NumberRange)
            )
        {
            return host.unsupported("an index outside of this range");
        }
        let part = part(host, &items, &range, backwards)?;
        return Ok(Some(host.list(part)));
    }
    let mut selected = Vec::new();
    select(host, &items, index, backwards, &mut selected)?;
    Ok(Some(host.list(selected)))
}

/// Whether `subList` of Groovy counts from the wrong end: it does for ranges
/// like `4..1`.
pub(crate) fn is_backwards(host: &mut dyn Host, receiver: Value) -> Result<bool> {
    let class = match host.object(receiver) {
        Some(Object::Range(range)) if range.class != Class::EmptyRange => range.class,
        _ => return Ok(false),
    };
    let reverse = range_property(host, receiver, "reverse")? == Some(Value::Boolean(true));
    if reverse && class != Class::IntRange {
        return host.unsupported("parts of a reversed range like 'd'..'a'");
    }
    Ok(reverse)
}

/// `receiver[n]`
fn item(host: &mut dyn Host, receiver: Value, n: i32) -> Result<Value> {
    match host.object(receiver) {
        Some(Object::List(list)) => {
            let at = place(n, list.items.len())?;
            Ok(list.items.get(at).copied().unwrap_or(Value::Null))
        }
        Some(Object::Array(array)) => {
            let at = place(n, array.items.len())?;
            let item = array.items.get(at).copied();
            item.ok_or_else(|| outside_array(at, array.items.len()))
        }
        Some(Object::Range(range)) => {
            let at = place(n, range.len())?;
            Ok(range.get(at).unwrap_or(Value::Null))
        }
        _ => {
            let items = items_of(host, receiver)?;
            let at = place(n, items.len()).ok();
            Ok(at
                .and_then(|at| items.get(at).copied())
                .unwrap_or(Value::Null))
        }
    }
}

fn outside_array(at: usize, size: usize) -> Box<Fault> {
    Fault::exception(
        "java.lang.ArrayIndexOutOfBoundsException",
        format!("Index {at} out of bounds for length {size}"),
    )
}

fn part(host: &dyn Host, items: &[Value], range: &Range, backwards: bool) -> Result<Vec<Value>> {
    if range.class == Class::EmptyRange {
        return Ok(Vec::new());
    }
    let (from, to, reverse) = borders(host, range, items.len())?;
    let (from, to) = check_part(from, to, items.len())?;
    let mut part = match backwards {
        true => items[items.len() - to..items.len() - from].to_vec(),
        false => items[from..to].to_vec(),
    };
    if reverse {
        part.reverse();
    }
    Ok(part)
}

/// Adds the items at several indexes to `out`.
fn select(
    host: &mut dyn Host,
    items: &[Value],
    indexes: Value,
    backwards: bool,
    out: &mut Vec<Value>,
) -> Result<()> {
    host.check_stack()?;
    for index in items_of(host, indexes)? {
        if let Some(range) = as_range(host, index) {
            out.extend(part(host, items, &range, backwards)?);
        } else if index.is(host.heap(), Class::Collection) {
            select(host, items, index, backwards, out)?;
        } else if let Some(n) = to_int(host.heap(), index) {
            let at = place(n, items.len())?;
            out.push(items.get(at).copied().unwrap_or(Value::Null));
        } else {
            return host.unsupported("other values than numbers as an index");
        }
    }
    Ok(())
}

/// `matcher[index]`
fn of_matcher(host: &mut dyn Host, receiver: Value, index: Value) -> Result<Option<Value>> {
    if !matches!(index, Value::Integer(_)) && !index.is(host.heap(), Class::Collection) {
        return Ok(None);
    }
    let matches = kept_items(host, receiver)?;
    let outside = |n: i64| {
        let (first, last) = (-(matches.len() as i64), matches.len() as i64 - 1);
        Fault::out_of_bounds(format!(
            "index is out of range {first}..{last} (index = {n})"
        ))
    };
    if let Some(range) = as_range(host, index) {
        let (from, to, _) = borders(host, &range, matches.len())?;
        if from < to && from >= 0 && to > matches.len() as i64 {
            return Err(outside(from.max(matches.len() as i64)));
        }
        let part = part(host, &matches, &range, false)?;
        return Ok(Some(host.list(part)));
    }
    if let Value::Integer(n) = index {
        let count = matches.len() as i32;
        if n < -count || n >= count {
            return Err(outside(n.into()));
        }
        // Groovy stops searching at the match.
        let at = place(n, matches.len())?;
        let matcher = host.matcher_mut(receiver);
        matcher.reset();
        for _ in 0..=at {
            matcher.find();
        }
        return Ok(Some(matches[at]));
    }
    let mut selected = Vec::new();
    for index in items_of(host, index)? {
        let many = index.is(host.heap(), Class::Collection);
        let index = match to_int(host.heap(), index) {
            Some(n) if !many => Value::Integer(n),
            _ => index,
        };
        let Some(found) = of_matcher(host, receiver, index)? else {
            return host.unsupported("other values than numbers as an index");
        };
        if many {
            selected.extend(items_of(host, found)?);
        } else {
            selected.push(found);
        }
    }
    Ok(Some(host.list(selected)))
}

/// `receiver[index] = value`, or `false` if Groovy has no such method.
pub(crate) fn put(
    host: &mut dyn Host,
    receiver: Value,
    index: Value,
    value: Value,
) -> Result<bool> {
    let heap = host.heap();
    if let Some(Object::Array(array)) = heap.object(receiver) {
        let Value::Integer(n) = index else {
            return Ok(false);
        };
        let (size, class) = (array.items.len(), array.class);
        let at = place(n, size)?;
        if at >= size {
            return Err(outside_array(at, size));
        }
        let value = match class {
            Class::StringArray => cast(host, value, Class::String)?,
            _ => value,
        };
        if let Some(Object::Array(array)) = host.heap_mut().object_mut(receiver) {
            array.items[at] = value;
        }
        return Ok(true);
    }
    if !receiver.is(heap, Class::List) {
        return Ok(false);
    }
    let is_number = index.is(heap, Class::Number);
    if !is_number && !index.is(heap, Class::List) {
        return Ok(false);
    }
    crate::list::check_mutable(host, receiver)?;
    let size = heap_len(host, receiver);
    if is_number {
        let n = to_int(host.heap(), index).unwrap_or(0);
        let at = place(n, size)?;
        if at > size + 10_000_000 {
            return host.unsupported("lists this long");
        }
        let Some(list) = host.heap_mut().list_mut(receiver) else {
            return Ok(false);
        };
        if at < size {
            list.items[at] = value;
        } else {
            list.items.resize(at, Value::Null);
            list.items.push(value);
            list.changes = list.changes.wrapping_add(1);
            host.heap_mut().grew((at + 1 - size) * size_of::<Value>());
        }
        return Ok(true);
    }
    let values = match value.is(host.heap(), Class::Collection) {
        true => Some(items_of(host, value)?),
        false => None,
    };
    if let Some(range) = as_range(host, index) {
        let (from, to, _) = borders(host, &range, size)?;
        let length = match range.class {
            Class::EmptyRange => size,
            Class::IntRange => size.max(usize::try_from(to).unwrap_or(0)),
            _ => return host.unsupported("this range as the index of a list to change"),
        };
        if length > size + 10_000_000 {
            return host.unsupported("lists this long");
        }
        if let Some(list) = host.heap_mut().list_mut(receiver) {
            list.items.resize(length, Value::Null);
            list.changes = list.changes.wrapping_add(1);
        }
        let (from, to) = check_part(from, to, length)?;
        let values = values.unwrap_or_else(|| vec![value]);
        let added = values.len() * size_of::<Value>();
        if let Some(list) = host.heap_mut().list_mut(receiver) {
            list.items.splice(from..to, values);
        }
        host.heap_mut().grew(added);
        return Ok(true);
    }
    put_many(host, receiver, index, value, values)?;
    Ok(true)
}

fn heap_len(host: &dyn Host, list: Value) -> usize {
    host.heap().items(list).map_or(0, <[Value]>::len)
}

/// `list[i, j] = value`
fn put_many(
    host: &mut dyn Host,
    receiver: Value,
    indexes: Value,
    value: Value,
    values: Option<Vec<Value>>,
) -> Result<()> {
    let indexes = items_of(host, indexes)?;
    if let Some(values) = &values
        && values.len() != indexes.len()
    {
        let (old, new) = (indexes.len(), values.len());
        let message = format!("Trying to replace {old} elements with {new} elements");
        return Err(Fault::illegal_argument(message));
    }
    if !indexes
        .iter()
        .all(|index| matches!(index, Value::Integer(_)))
    {
        return host.unsupported("other values than integers as indexes to change");
    }
    for (at, index) in indexes.into_iter().enumerate() {
        match &values {
            Some(values) => {
                put(host, receiver, index, values[at])?;
            }
            None => {
                let n = to_int(host.heap(), index).unwrap_or(0);
                let size = heap_len(host, receiver);
                if n < 0 || n as usize >= size {
                    let message = format!("Index {n} out of bounds for length {size}");
                    return Err(Fault::out_of_bounds(message));
                }
                put(host, receiver, index, value)?;
            }
        }
    }
    Ok(())
}
