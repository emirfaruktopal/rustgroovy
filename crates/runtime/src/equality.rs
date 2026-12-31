//! Equality, hash codes, and maps and sets that use them.

use num_bigint::BigInt;

use crate::format::identity;
use crate::operators::equal_simple;
use crate::{
    Class, Fault, Heap, Host, Object, Result, Table, Text, Time, Value, compare, entry_value,
    is_true, items_of, ordered_ids, to_text,
};

/// `a == b`
pub fn equal(host: &mut dyn Host, a: Value, b: Value) -> Result<bool> {
    if a != b && (needs_copy(host, a) || needs_copy(host, b)) {
        return with_copies(host, a, b, equal);
    }
    let heap = host.heap();
    let is_list = |value: Value| value.is(heap, Class::List);
    if a != b && is_list(a) && is_list(b) {
        return equal_items(host, a, b, equal);
    }
    if let Some(equal) = equal_simple(host, a, b)? {
        return Ok(equal);
    }
    let heap = host.heap();
    let is_array = |value: Value| value.is_array(heap);
    let is_list = |value: Value| value.is(heap, Class::List);
    let both = |class: Class| a.is(heap, class) && b.is(heap, class);
    if (is_array(a) && (is_array(b) || is_list(b))) || (is_list(a) && is_array(b)) {
        return equal_items(host, a, b, equal);
    }
    let is_entry = |value: Value| matches!(heap.object(value), Some(Object::Entry(_)));
    if is_entry(a) && is_entry(b) {
        let (a_key, a_value) = entry_parts(heap, a);
        let (b_key, b_value) = entry_parts(heap, b);
        return Ok(java_equals(host, a_key, b_key)? && equal(host, a_value, b_value)?);
    }
    if both(Class::Map) {
        return Ok(has_same_keys(host, a, b)? && equal_maps(host, a, b, equal)?);
    }
    if both(Class::Set) {
        return releasing(host, |host| equal_sets(host, a, b));
    }
    java_equals(host, a, b)
}

/// Whether a value is a list, set or map that stays in a JVM.
fn needs_copy(host: &dyn Host, value: Value) -> bool {
    let kind = host.heap().java_collection(value);
    kind.is_some_and(|kind| kind != Class::Collection)
}

fn with_copies(host: &mut dyn Host, a: Value, b: Value, equals: Equals) -> Result<bool> {
    host.check_stack()?;
    releasing(host, |host| {
        let mut plain = |value| {
            if needs_copy(host, value) {
                host.copy_java(value)
            } else {
                Ok(value)
            }
        };
        let (a, b) = (plain(a)?, plain(b)?);
        equals(host, a, b)
    })
}

fn entry_parts(heap: &Heap, entry: Value) -> (Value, Value) {
    match heap.object(entry) {
        Some(Object::Entry(parts)) => (parts.key, entry_value(heap, entry)),
        _ => unreachable!("this is an entry"),
    }
}

/// The items of a value, which are kept because comparing them can run code of
/// the script.
fn kept_items(host: &mut dyn Host, value: Value) -> Result<Vec<Value>> {
    let items = items_of(host, value)?;
    items.iter().for_each(|item| host.keep(*item));
    Ok(items)
}

/// Forgets what this kept.
fn releasing<T>(host: &mut dyn Host, work: impl FnOnce(&mut dyn Host) -> Result<T>) -> Result<T> {
    let kept = host.kept();
    let result = work(host);
    host.release(kept);
    result
}

type Equals = fn(&mut dyn Host, Value, Value) -> Result<bool>;

fn equal_items(host: &mut dyn Host, a: Value, b: Value, equals: Equals) -> Result<bool> {
    host.check_stack()?;
    releasing(host, |host| {
        let (a, b) = (kept_items(host, a)?, kept_items(host, b)?);
        if a.len() != b.len() {
            return Ok(false);
        }
        for (a, b) in a.into_iter().zip(b) {
            if !equals(host, a, b)? {
                return Ok(false);
            }
        }
        Ok(true)
    })
}

/// Whether `a` finds the keys of `b`. That `b` finds those of `a` does not imply
/// it if one of them is a sorted map, which only compares the keys.
fn has_same_keys(host: &mut dyn Host, a: Value, b: Value) -> Result<bool> {
    if host.table(a).len() != host.table(b).len() {
        return Ok(false);
    }
    if host.table(a).sorted_ids().is_none() && host.table(b).sorted_ids().is_none() {
        return Ok(true);
    }
    for id in ordered_ids(host, b) {
        let key = host.table(b).key(id);
        if let Some(key) = key
            && find_other_key(host, a, key)?.is_none()
        {
            return Ok(false);
        }
    }
    Ok(true)
}

fn equal_maps(host: &mut dyn Host, a: Value, b: Value, equals: Equals) -> Result<bool> {
    host.check_stack()?;
    if host.table(a).len() != host.table(b).len() {
        return Ok(false);
    }
    let ids: Vec<u64> = host.table(a).ids().collect();
    for id in ids {
        let table = host.table(a);
        let Some((key, value)) = table.key(id).zip(table.value(id)) else {
            continue;
        };
        let Some(other) = find_other_key(host, b, key)? else {
            return Ok(false);
        };
        let other = host.table(b).value(other).unwrap_or(Value::Null);
        if !equals(host, value, other)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn equal_sets(host: &mut dyn Host, a: Value, b: Value) -> Result<bool> {
    host.check_stack()?;
    let a = kept_items(host, a)?;
    let mut others = kept_items(host, b)?;
    if a.len() != others.len() {
        return Ok(false);
    }
    for item in a {
        let mut found = None;
        for (index, other) in others.iter().enumerate() {
            if equal(host, item, *other)? {
                found = Some(index);
                break;
            }
        }
        match found {
            Some(index) => others.swap_remove(index),
            None => return Ok(false),
        };
    }
    Ok(true)
}

/// What `a.equals(b)` returns in Java. Unlike `==`, this needs equal classes.
pub fn java_equals(host: &mut dyn Host, a: Value, b: Value) -> Result<bool> {
    if a != b && (needs_copy(host, a) || needs_copy(host, b)) {
        return with_copies(host, a, b, java_equals);
    }
    let heap = host.heap();
    Ok(match (a, b) {
        // NaN equals itself here, but 0.0 does not equal -0.0.
        (Value::Float(a), Value::Float(b)) => a.to_bits() == b.to_bits(),
        (Value::Double(a), Value::Double(b)) => a.to_bits() == b.to_bits(),
        _ if a == b => true,
        // A `TreeSet` has another definition for scripts.
        (Value::Class(a), Value::Class(b)) => a.name() == b.name(),
        (Value::Object(_), _) if a.as_instance(heap).is_some() => {
            let equal = host.invoke(a, "equals", &[b])?;
            is_true(host, equal)?
        }
        _ if let (Some((_, a)), Some((_, b))) = (a.as_proxy(heap), b.as_proxy(heap)) => a == b,
        (Value::Object(x), Value::Object(y)) => match (heap.get(x), heap.get(y)) {
            (Object::String(a), Object::String(b)) => a == b,
            (Object::GString(_), Object::GString(_)) => to_text(host, a)? == to_text(host, b)?,
            (Object::BigInteger(a), Object::BigInteger(b)) => a == b,
            (Object::BigDecimal(a), Object::BigDecimal(b)) => a == b,
            (Object::File(a), Object::File(b)) => a == b,
            (Object::Time(Time::Formatter(_)), Object::Time(Time::Formatter(_))) => {
                // Java compares their places in memory.
                return host.unsupported("comparing objects of DateTimeFormatter");
            }
            (Object::Time(Time::DateFormat(_)), Object::Time(Time::DateFormat(_))) => {
                return host.unsupported("comparing objects of SimpleDateFormat");
            }
            (Object::Time(a), Object::Time(b)) => a == b,
            (Object::BitSet(a), Object::BitSet(b)) => a == b,
            (
                Object::List(_) | Object::SubList(_) | Object::Range(_),
                Object::List(_) | Object::SubList(_) | Object::Range(_),
            ) => equal_items(host, a, b, java_equals)?,
            (Object::Entry(_), Object::Entry(_)) => {
                let (a_key, a_value) = entry_parts(heap, a);
                let (b_key, b_value) = entry_parts(heap, b);
                java_equals(host, a_key, b_key)? && java_equals(host, a_value, b_value)?
            }
            _ if a.is(heap, Class::Map) && b.is(heap, Class::Map) => {
                equal_maps(host, a, b, java_equals)?
            }
            _ if a.is(heap, Class::Set) && b.is(heap, Class::Set) => releasing(host, |host| {
                let (a, others) = (kept_items(host, a)?, items_of(host, b)?);
                if a.len() != others.len() {
                    return Ok(false);
                }
                for item in a {
                    if !contains(host, b, item)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            })?,
            (Object::Entry(_), Object::Instance(_)) if b.is(heap, Class::Entry) => {
                return host.unsupported("comparing map entries with those of Java");
            }
            _ => false,
        },
        _ => false,
    })
}

/// What `value.hashCode()` returns.
pub fn java_hash(host: &mut dyn Host, value: Value) -> Result<i32> {
    let long = |bits: u64| (bits ^ (bits >> 32)) as i32;
    Ok(match value {
        Value::Null => 0,
        Value::Boolean(true) => 1231,
        Value::Boolean(false) => 1237,
        Value::Character(unit) => unit.into(),
        Value::Byte(n) => n.into(),
        Value::Short(n) => n.into(),
        Value::Integer(n) => n,
        Value::Long(n) => long(n as u64),
        Value::Float(n) if n.is_nan() => 0x7fc0_0000,
        Value::Float(n) => n.to_bits() as i32,
        Value::Double(n) if n.is_nan() => 0x7ff8_0000,
        Value::Double(n) => long(n.to_bits()),
        Value::Class(_) | Value::Script => identity(value),
        Value::Object(handle) => match host.heap().get(handle) {
            Object::String(text) => text.java_hash(),
            Object::File(path) => Text::from(&**path).java_hash() ^ 1_234_321,
            Object::BitSet(bits) => bits.java_hash(),
            Object::Time(Time::Zone(_)) => {
                return host.unsupported("the hash code of a time zone");
            }
            Object::Time(Time::Calendar(_)) => {
                return host.unsupported("the hash code of a Calendar");
            }
            Object::Time(time) => match time.java_hash() {
                Some(hash) => hash,
                // Equal constants need the same hash code.
                None => Text::from(&*time.to_string()).java_hash(),
            },
            Object::BigInteger(n) => big_integer_hash(n),
            // The value of a small number, 31 times, plus the scale.
            Object::BigDecimal(n) => {
                let hash = match i64::try_from(n.unscaled()) {
                    Ok(small) => {
                        let magnitude = small.unsigned_abs();
                        let hash = ((magnitude >> 32) as i32)
                            .wrapping_mul(31)
                            .wrapping_add(magnitude as u32 as i32);
                        if small < 0 { hash.wrapping_neg() } else { hash }
                    }
                    Err(_) => big_integer_hash(n.unscaled()),
                };
                hash.wrapping_mul(31).wrapping_add(n.scale())
            }
            Object::Closure(_) => {
                let closure = value.as_proxy(host.heap());
                identity(closure.map_or(value, |(_, closure)| closure))
            }
            Object::GString(_) => 37_i32.wrapping_add(to_text(host, value)?.java_hash()),
            Object::Range(range) if range.class == Class::IntRange => {
                let (low, high, _) = range.integers().unwrap_or((0, 0, false));
                let sum = low.wrapping_add(high);
                (sum.wrapping_add(1).wrapping_mul(sum) / 2).wrapping_add(high)
            }
            Object::List(_) | Object::SubList(_) | Object::Range(_) => {
                host.check_stack()?;
                releasing(host, |host| {
                    let mut hash = 1_i32;
                    for item in kept_items(host, value)? {
                        let item = java_hash(host, item)?;
                        hash = hash.wrapping_mul(31).wrapping_add(item);
                    }
                    Ok(hash)
                })?
            }
            Object::Entry(_) => {
                let (key, value) = entry_parts(host.heap(), value);
                java_hash(host, key)? ^ java_hash(host, value)?
            }
            Object::View(view) if view.class == Class::Values => identity(value),
            Object::Map(_) | Object::MapWithDefault { .. } | Object::Set(_) | Object::View(_) => {
                host.check_stack()?;
                releasing(host, |host| {
                    let mut hash = 0_i32;
                    for item in kept_items(host, value)? {
                        hash = hash.wrapping_add(java_hash(host, item)?);
                    }
                    Ok(hash)
                })?
            }
            Object::Instance(_) => match host.invoke(value, "hashCode", &[])? {
                Value::Integer(hash) => hash,
                _ => return host.unsupported("this result of `hashCode`"),
            },
            _ => identity(value),
        },
    })
}

fn big_integer_hash(n: &BigInt) -> i32 {
    let digits = n.magnitude().to_u32_digits();
    let hash = digits.iter().rev().fold(0, |hash: i32, &digit| {
        hash.wrapping_mul(31).wrapping_add(digit as i32)
    });
    if n.sign() == num_bigint::Sign::Minus {
        hash.wrapping_neg()
    } else {
        hash
    }
}

/// Finds the entry of a map or set with this key.
pub fn find_key(host: &mut dyn Host, table: Value, key: Value) -> Result<Option<u64>> {
    if let Some(ids) = host.table(table).sorted_ids().cloned() {
        return Ok(find_sorted(host, table, &ids, key)?.ok());
    }
    if host.table(table).is_empty() {
        return Ok(None);
    }
    let hash = java_hash(host, key)?;
    find_hashed(host, table, hash, key)
}

/// Finds a key of a sorted map like Java, which only compares the keys. Returns
/// the id, or the place for a new key.
fn find_sorted(
    host: &mut dyn Host,
    map: Value,
    ids: &[u64],
    key: Value,
) -> Result<std::result::Result<u64, usize>> {
    if key == Value::Null {
        return Err(Fault::bare("java.lang.NullPointerException"));
    }
    let class = key.class(host.heap());
    let first = ids.first().and_then(|id| host.table(map).key(*id));
    // Java casts the keys to the class of the others.
    if class.is_none_or(|class| !class.extends(Class::Comparable))
        || first.is_some_and(|first| {
            first.class(host.heap()) != class && !is_text_key(host.heap(), key, first)
        })
    {
        return host.unsupported("keys of different classes in a sorted map");
    }
    let (mut low, mut high) = (0, ids.len());
    while low < high {
        let middle = usize::midpoint(low, high);
        let other = host.table(map).key(ids[middle]).unwrap_or(Value::Null);
        match compare_keys(host, key, other)? {
            0 => return Ok(Ok(ids[middle])),
            n if n < 0 => high = middle,
            _ => low = middle + 1,
        }
    }
    Ok(Err(low))
}

/// `a.compareTo(b)`, which Java calls even if both are the same object.
fn compare_keys(host: &mut dyn Host, a: Value, b: Value) -> Result<i32> {
    if a.as_instance(host.heap()).is_none() {
        return compare(host, a, b);
    }
    match host.invoke(a, "compareTo", &[b])? {
        Value::Integer(order) => Ok(order),
        _ => host.unsupported("this result of `compareTo`"),
    }
}

fn find_hashed(host: &mut dyn Host, table: Value, hash: i32, key: Value) -> Result<Option<u64>> {
    let mut probe = host.table(table).probe(hash);
    while let Some(id) = host.table(table).candidate(&mut probe) {
        let candidate = host.table(table).key(id).unwrap_or(Value::Null);
        if java_equals(host, key, candidate)? {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// Like `find_key` for comparing maps, where Java ignores that a sorted map
/// cannot contain the key.
fn find_other_key(host: &mut dyn Host, table: Value, key: Value) -> Result<Option<u64>> {
    let first = host.table(table).sorted_ids().and_then(|ids| ids.first());
    let first = first.and_then(|id| host.table(table).key(*id));
    if let Some(first) = first {
        let heap = host.heap();
        let fits = key.class(heap) == first.class(heap)
            || is_text_key(heap, key, first)
            || key.as_instance(heap).is_some()
            || first.as_instance(heap).is_some();
        if key == Value::Null || !fits {
            return Ok(None);
        }
    }
    find_key(host, table, key)
}

/// Whether this is a `GString`, which can be compared to the strings of a sorted
/// map.
fn is_text_key(heap: &Heap, key: Value, first: Value) -> bool {
    key.class(heap) == Some(Class::GStringImpl) && first.class(heap) == Some(Class::String)
}

pub fn map_get(host: &mut dyn Host, map: Value, key: Value) -> Result<Option<Value>> {
    let id = find_key(host, map, key)?;
    Ok(id.and_then(|id| host.table(map).value(id)))
}

/// Sets the value of a key in a map, or adds an item to a set. Returns the old
/// value.
pub fn map_put(host: &mut dyn Host, map: Value, key: Value, value: Value) -> Result<Option<Value>> {
    let heap = host.heap();
    let class = match heap.object(map) {
        Some(Object::MapWithDefault { map, .. }) => map.class(heap),
        _ => map.class(heap),
    };
    if matches!(class, Some(Class::TreeMap | Class::TreeSet)) {
        return put_sorted(host, map, key, value);
    }
    if class == Some(Class::UnmodifiableMap) {
        return Err(Fault::bare("java.lang.UnsupportedOperationException"));
    }
    // Java casts the key to `String` and fails with a long message.
    if class == Some(Class::LazyMap) && !key.is(host.heap(), Class::String) {
        return host.unsupported("keys of a LazyMap that are no strings");
    }
    let hash = java_hash(host, key)?;
    if let Some(id) = find_hashed(host, map, hash, key)? {
        let old = host.table(map).value(id);
        host.table_mut(map).set_value(id, value);
        return Ok(old);
    }
    host.table_mut(map).insert(hash, key, value);
    // Roughly what an entry and its share of the index need.
    host.heap_mut().grew(48);
    Ok(None)
}

fn put_sorted(host: &mut dyn Host, map: Value, key: Value, value: Value) -> Result<Option<Value>> {
    let ids = host.table(map).sorted_ids().cloned().unwrap_or_default();
    if key == Value::Null && ids.is_empty() {
        return Err(Fault::null_pointer(
            "Cannot invoke \"java.lang.Comparable.compareTo(Object)\" because \"k1\" is null",
        ));
    }
    let at = match find_sorted(host, map, &ids, key)? {
        Ok(id) => {
            let old = host.table(map).value(id);
            host.table_mut(map).set_value(id, value);
            return Ok(old);
        }
        Err(at) => at,
    };
    if ids.is_empty() {
        // Java checks this way that the first key can be compared.
        compare_keys(host, key, key)?;
    }
    let first = ids.first().and_then(|id| host.table(map).key(*id));
    if first.is_some_and(|first| is_text_key(host.heap(), key, first)) {
        // The strings could not be compared to this key afterwards.
        return host.unsupported("keys of different classes in a sorted map");
    }
    // The table would copy the order while it is shared.
    drop(ids);
    host.table_mut(map).insert_sorted(at, key, value);
    host.heap_mut().grew(48);
    Ok(None)
}

/// Removes a key from a map or set. Returns its value.
pub fn map_remove(host: &mut dyn Host, map: Value, key: Value) -> Result<Option<Value>> {
    let Some(id) = find_key(host, map, key)? else {
        return Ok(None);
    };
    let old = host.table(map).value(id);
    host.table_mut(map).remove(id);
    Ok(old)
}

/// Makes a set with these items. Nothing keeps it.
pub fn new_set(host: &mut dyn Host, class: Class, items: &[Value]) -> Result<Value> {
    let table = match class {
        // Java makes room for the items of the collection in advance.
        Class::HashSet => Table::with_java_capacity((items.len() * 4).div_ceil(3).max(16)),
        Class::TreeSet => Table::sorted(),
        _ => Table::default(),
    };
    let set = host.heap_mut().set(class, table);
    host.keep(set);
    for item in items {
        map_put(host, set, *item, Value::Null)?;
    }
    Ok(set)
}

/// What `container.contains(item)` returns for a collection.
pub fn contains(host: &mut dyn Host, container: Value, item: Value) -> Result<bool> {
    let heap = host.heap();
    match heap.object(container) {
        Some(Object::Set(_)) => return Ok(find_key(host, container, item)?.is_some()),
        Some(Object::View(view)) if view.class == Class::KeySet => {
            let map = view.map;
            return Ok(find_key(host, map, item)?.is_some());
        }
        Some(Object::Range(range)) => {
            if let Some((low, high, _)) = range.integers() {
                return Ok(match item {
                    Value::Integer(n) => (low..=high).contains(&n),
                    _ => match host.object(item) {
                        Some(Object::BigInteger(n)) => {
                            *n >= BigInt::from(low) && *n <= BigInt::from(high)
                        }
                        _ => false,
                    },
                });
            }
            if item == Value::Null {
                return Ok(false);
            }
            for other in range.items.clone() {
                if equal(host, item, other)? {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        _ => {}
    }
    releasing(host, |host| {
        for other in kept_items(host, container)? {
            let equal = match item {
                Value::Null => other == Value::Null,
                _ => java_equals(host, item, other)?,
            };
            if equal {
                return Ok(true);
            }
        }
        Ok(false)
    })
}

/// Whether `value` matches `case` in a `switch`.
pub fn is_case(host: &mut dyn Host, case: Value, value: Value) -> Result<bool> {
    if case == Value::Null {
        return Ok(value == Value::Null);
    }
    let heap = host.heap();
    if let Value::Class(class) = case {
        let from = match value {
            Value::Class(other) => Some(other),
            _ => value.class(heap),
        };
        return from.map_or(Ok(false), |from| host.is_subclass(from, class));
    }
    match heap.object(case) {
        Some(Object::Instance(_)) if let Some(kind) = heap.java_collection(case) => {
            let name = if kind == Class::Map {
                "get"
            } else {
                "contains"
            };
            let found = host.invoke(case, name, &[value])?;
            return is_true(host, found);
        }
        Some(Object::Instance(_)) => {
            let found = host.invoke(case, "isCase", &[value])?;
            return is_true(host, found);
        }
        Some(Object::Closure(_)) if case.as_proxy(heap).is_none() => {
            let result = host.call(case, &[value])?;
            return is_true(host, result);
        }
        Some(Object::Pattern(regex)) => {
            let regex = regex.clone();
            if value == Value::Null {
                return Ok(false);
            }
            let text = to_text(host, value)?;
            return Ok(regex.matches(&text).is_some());
        }
        _ => {}
    }
    if case.is(heap, Class::Map) {
        let found = map_get(host, case, value)?;
        return match found {
            Some(found) => is_true(host, found),
            None => Ok(false),
        };
    }
    if case.is(heap, Class::Collection) || case.is_array(heap) {
        return contains(host, case, value);
    }
    if value == Value::Null {
        return Ok(false);
    }
    if case.is_text(heap) {
        return Ok(to_text(host, case)? == to_text(host, value)?);
    }
    let is_number = |value: Value| value.is(heap, Class::Number);
    if is_number(case) && is_number(value) {
        return Ok(compare(host, case, value)? == 0);
    }
    java_equals(host, case, value)
}

/// `value in container`
pub fn is_in(host: &mut dyn Host, value: Value, container: Value) -> Result<bool> {
    let heap = host.heap();
    if value.is_text(heap) && container.is_text(heap) {
        let needle = to_text(host, value)?;
        return Ok(to_text(host, container)?.find(&needle, 0).is_some());
    }
    if heap.java_collection(container) == Some(Class::Map) {
        let found = host.invoke(container, "containsKey", &[value])?;
        return is_true(host, found);
    }
    if container.is(heap, Class::Map) {
        return Ok(find_key(host, container, value)?.is_some());
    }
    is_case(host, container, value)
}

/// Reads a regular expression.
pub fn compile(pattern: &Text) -> Result<std::rc::Rc<rustgroovy_regex::Regex>> {
    let units: Vec<u16> = pattern.units().collect();
    rustgroovy_regex::Regex::new(&units)
        .map(std::rc::Rc::new)
        .map_err(|error| match error {
            rustgroovy_regex::Error::Unsupported(feature) => Fault::unsupported(feature),
            rustgroovy_regex::Error::Invalid { message, index } => {
                let mut text = message;
                if let Some(index) = index {
                    text += &format!(" near index {index}");
                }
                text.push('\n');
                text += &pattern.to_output();
                if let Some(index) = index.filter(|index| *index < pattern.len()) {
                    text.push('\n');
                    text += &" ".repeat(index);
                    text.push('^');
                }
                Fault::exception("java.util.regex.PatternSyntaxException", text)
            }
        })
}
