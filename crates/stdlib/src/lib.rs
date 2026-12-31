//! The methods and properties of built-in classes.
//!
//! Only calls that do exactly the same as in Groovy are handled here. Any other
//! call ends in [`missing_method`], which knows whether Groovy has the method.

mod bits;
mod calendar;
mod callback;
mod class;
mod closure;
mod date;
mod date_format;
mod file;
mod index;
mod instance;
mod iterate;
mod iterator;
mod json;
mod list;
mod map;
mod number;
mod pattern;
mod printf;
mod sort;
mod string;
mod time;
mod time_format;
mod zoned;

pub use closure::{closure_property, method_closure, set_closure_property};
pub use file::new_file;
pub use json::new_json;
pub use map::property_of_items;
pub use pattern::{matches, new_matcher, new_pattern};
pub use printf::sprintf;

use rustgroovy_runtime::{
    BigDecimal, Buffer, Class, Fault, GString, Heap, Host, List, Object, Operator, Result, Table,
    TextBuilder, Value, binary, capitalized, cast, compare, convert_as, equal, has_method,
    has_property, identity, inspect, is_case, is_true, items_of, java_equals, java_hash, map_put,
    missing_method, missing_property, new_set, other_spelling, read_only_property, static_member,
    step, takes_interface, to_java_text, to_text, write_only_property,
};

/// The copy of a list or map that an object of an `@Immutable` class keeps.
pub fn immutable_copy(host: &mut dyn Host, value: Value) -> Result<Value> {
    if value.is(host.heap(), Class::List) {
        let items = items_of(host, value)?;
        return Ok(host.heap_mut().allocate(Object::List(List {
            class: Class::UnmodifiableList,
            items,
            changes: 0,
        })));
    }
    match value.class(host.heap()) {
        None => Ok(Value::Null),
        Some(Class::LinkedHashMap | Class::UnmodifiableMap) => {
            let table = host.table(value).clone();
            Ok(host.heap_mut().map(Class::UnmodifiableMap, table))
        }
        Some(class) => {
            let feature = format!("{} as a property of an @Immutable class", class.name());
            Err(Fault::unsupported(feature))
        }
    }
}

/// Creates a collection, a map, a `BitSet`, a `BigDecimal` or a `StringBuilder`, or returns `None` for
/// other classes and arguments.
pub fn new_object(host: &mut dyn Host, class: Class, args: &[Value]) -> Result<Option<Value>> {
    if let (Class::BigDecimal, [text]) = (class, args)
        && text.is(host.heap(), Class::CharSequence)
    {
        let text = to_text(host, *text)?;
        // Java has many different messages for text that is not a number.
        let number = BigDecimal::parse(&text.to_output());
        return Ok(number.map(|number| host.heap_mut().big_decimal(number)));
    }
    match class {
        Class::BitSet => return bits::new(host, args),
        Class::Date => return date::new(host, args),
        Class::SimpleDateFormat => return date_format::new_object(host, args),
        Class::GregorianCalendar => return calendar::new(host, args),
        _ => {}
    }
    if class == Class::String {
        return string::new(host, args);
    }
    let is = |of: Class| matches!(args, [arg] if arg.is(host.heap(), of));
    let (is_collection, is_map) = (is(Class::Collection), is(Class::Map));
    let capacity = match args {
        [] => None,
        [Value::Integer(size)] if *size >= 0 => Some(*size as usize),
        [_] if is_collection || is_map => None,
        [text] if text.is(host.heap(), Class::CharSequence) => None,
        _ => return Ok(None),
    };
    let is_new = capacity.is_some() || args.is_empty();
    Ok(Some(match class {
        Class::StringBuilder | Class::StringBuffer
            if is_new || args[0].is(host.heap(), Class::CharSequence) =>
        {
            let mut text = TextBuilder::new();
            if !is_new {
                text.push_text(&to_text(host, args[0])?);
            }
            host.heap_mut()
                .allocate(Object::Buffer(Buffer { class, text }))
        }
        Class::ArrayList | Class::LinkedHashSet | Class::HashSet if is_new || is_collection => {
            let items = match args {
                [items] if is_collection => items_of(host, *items)?,
                _ => Vec::new(),
            };
            match (class, capacity) {
                (Class::ArrayList, _) => host.list(items),
                (Class::HashSet, Some(size)) => host
                    .heap_mut()
                    .set(class, Table::with_java_capacity(size.max(1))),
                _ => new_set(host, class, &items)?,
            }
        }
        Class::TreeMap if args.is_empty() => host.heap_mut().map(class, Table::sorted()),
        Class::TreeMap if is_map => map::sorted_map(host, args[0])?,
        Class::LinkedHashMap | Class::HashMap if is_new || is_map => {
            let table = match (class, capacity) {
                (Class::HashMap, Some(size)) => Table::with_java_capacity(size.max(1)),
                _ => Table::default(),
            };
            let map = host.heap_mut().map(class, table);
            host.keep(map);
            if is_map {
                map::put_all(host, map, args[0])?;
            }
            map
        }
        _ => return Ok(None),
    }))
}

/// Calls a method on a value. The caller keeps the receiver and the arguments.
pub fn call_method(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Value> {
    let kept = host.kept();
    let result = dispatch(host, receiver, name, args);
    host.release(kept);
    result
}

/// Whether a string calls closures when it needs its text.
fn is_lazy(heap: &Heap, string: &GString) -> bool {
    let mut values = string.values.iter();
    values.any(|value| value.is(heap, Class::Closure))
}

/// Whether a method does something else for a GString than for its text.
fn has_own_version(name: &str) -> bool {
    matches!(
        name,
        "plus"
            | "leftShift"
            | "equals"
            | "hashCode"
            | "getClass"
            | "is"
            | "with"
            | "tap"
            | "inspect"
    ) || name.starts_with("each")
        || name.starts_with("get")
}

/// Refuses to take an object that was made from a closure for the closure.
fn check_proxies(host: &dyn Host, receiver: Value, name: &str, args: &[Value]) -> Result<()> {
    let as_value = matches!(
        name,
        "add"
            | "leftShift"
            | "put"
            | "putAt"
            | "putIfAbsent"
            | "get"
            | "getAt"
            | "getOrDefault"
            | "contains"
            | "containsKey"
            | "containsValue"
            | "indexOf"
            | "lastIndexOf"
            | "remove"
            | "equals"
            | "is"
            | "plus"
            | "minus"
            | "push"
            | "print"
            | "println"
    );
    for (index, arg) in args.iter().enumerate() {
        if arg.as_proxy(host.heap()).is_some()
            && !as_value
            && !takes_interface(host.heap(), receiver, name, args, index)
        {
            return Err(Fault::unsupported(format!(
                "passing an object made from a closure to {name}()"
            )));
        }
    }
    Ok(())
}

fn dispatch(host: &mut dyn Host, receiver: Value, name: &str, args: &[Value]) -> Result<Value> {
    check_proxies(host, receiver, name, args)?;
    let result = match receiver {
        Value::Null | Value::Boolean(_) | Value::Script => None,
        Value::Class(class) => return class::call_static(host, class, name, args),
        Value::Character(unit) => string::call_on_character(unit, name, args),
        Value::Object(_) => match host.object(receiver) {
            Some(Object::GString(string)) if is_lazy(host.heap(), string) => {
                if !has_own_version(name) {
                    // Every look at the text calls the closures again.
                    let text = to_text(host, receiver)?;
                    let text = host.string(text);
                    host.keep(text);
                    if has_method(host.heap(), text, name, args) {
                        return dispatch(host, text, name, args);
                    }
                }
                None
            }
            Some(Object::String(_) | Object::GString(_)) => {
                string::call(host, receiver, name, args)?
            }
            Some(Object::Buffer(_))
                if matches!(
                    name,
                    "toList" | "toSet" | "take" | "drop" | "takeRight" | "dropRight"
                ) =>
            {
                let text = to_text(host, receiver)?;
                let text = host.string(text);
                host.keep(text);
                return dispatch(host, text, name, args);
            }
            Some(Object::Buffer(_)) => string::call_on_buffer(host, receiver, name, args)?,
            Some(Object::BigInteger(_) | Object::BigDecimal(_)) => {
                number::call(host, receiver, name, args)?
            }
            Some(Object::Map(_) | Object::MapWithDefault { .. }) => {
                map::call(host, receiver, name, args)?
            }
            Some(Object::Entry(_)) => map::call_entry(host, receiver, name, args)?,
            Some(Object::Pattern(_)) => pattern::call_pattern(host, receiver, name, args)?,
            Some(Object::Matcher(_)) => pattern::call_matcher(host, receiver, name, args)?,
            Some(Object::BitSet(_)) => bits::call(host, receiver, name, args)?,
            Some(Object::File(_)) => file::call(host, receiver, name, args)?,
            Some(Object::Writer(_)) => file::call_writer(host, receiver, name, args)?,
            Some(Object::Json(_)) => json::call(host, receiver, name, args)?,
            Some(Object::Time(_)) => time::call(host, receiver, name, args)?,
            Some(Object::Closure(_)) => closure::call(host, receiver, name, args)?,
            Some(Object::Instance(_)) => instance::call(host, receiver, name, args)?,
            Some(Object::Iterator(_)) => instance::call_iterator(host, receiver, name, args)?,
            _ => list::call(host, receiver, name, args)?,
        },
        _ => number::call(host, receiver, name, args)?,
    };
    if let Some(value) = result {
        return Ok(value);
    }
    if let [arg] = args
        && !is_collection(host.heap(), receiver)
        && receiver.as_instance(host.heap()).is_none()
        && let Some(op) = operator(name)
    {
        return binary(host, op, receiver, *arg);
    }
    let is_list = matches!(
        host.object(receiver),
        Some(Object::List(_) | Object::SubList(_))
    );
    if receiver != Value::Null
        && (is_list || has_method(host.heap(), receiver, name, args))
        && let Some(value) = iterate::call(host, receiver, name, args)?
    {
        return Ok(value);
    }
    call_on_any(host, receiver, name, args)
}

/// Methods that every value has.
fn call_on_any(host: &mut dyn Host, receiver: Value, name: &str, args: &[Value]) -> Result<Value> {
    if receiver == Value::Null {
        match (name, args) {
            ("equals", [other]) => return Ok(Value::Boolean(*other == Value::Null)),
            ("hashCode", _) => {
                return Err(Fault::null_pointer(
                    "Cannot invoke method hashCode() on null object",
                ));
            }
            ("each" | "eachWithIndex", [closure]) if callback::is_closure(host, *closure) => {
                return Ok(Value::Null);
            }
            ("collect", [closure]) if callback::is_closure(host, *closure) => {
                return Ok(host.list(Vec::new()));
            }
            _ => {}
        }
    }
    if let ("with" | "tap", [closure]) = (name, args)
        && callback::is_closure(host, *closure)
    {
        if receiver == Value::Null {
            return host.unsupported("`with` and `tap` of null");
        }
        let result = closure::call_delegated(host, *closure, receiver, &[receiver])?;
        return Ok(if name == "with" { result } else { receiver });
    }
    match (name, args) {
        ("getAt", [index]) if receiver != Value::Null => {
            if let Some(value) = index_value(host, receiver, *index)? {
                return Ok(value);
            }
        }
        ("putAt", [index, value]) if receiver != Value::Null => {
            if put_value(host, receiver, *index, *value)? {
                return Ok(if receiver.is(host.heap(), Class::Map) {
                    *value
                } else {
                    Value::Null
                });
            }
        }
        // What it returns depends on whether it has built its map yet.
        ("clone", []) if receiver.class(host.heap()) == Some(Class::LazyMap) => {
            return host.unsupported("the method LazyMap.clone()");
        }
        ("clone", []) if let Some(Object::Array(array)) = host.object(receiver) => {
            let copy = Object::Array(array.clone());
            return Ok(host.heap_mut().allocate(copy));
        }
        ("clone", [])
            if receiver != Value::Null && !has_method(host.heap(), receiver, name, args) =>
        {
            return Err(Fault::bare("java.lang.CloneNotSupportedException"));
        }
        // Groovy looks for a closure in the property before it gives up.
        ("first" | "last", [_, ..])
            if !has_method(host.heap(), receiver, name, args)
                && receiver
                    .class(host.heap())
                    .is_some_and(|class| has_property(class, name))
                && receiver.is(host.heap(), Class::Collection)
                && items_of(host, receiver)?.is_empty() =>
        {
            return Err(Fault::bare("java.util.NoSuchElementException"));
        }
        ("getProperty", [property])
            if matches!(
                receiver.class(host.heap()),
                Some(Class::Closure | Class::GStringImpl)
            ) =>
        {
            if let Some(property) = property.as_string(host.heap()) {
                let property = property.to_output();
                return host.property(receiver, &property);
            }
        }
        ("iterator", [])
            if is_collection(host.heap(), receiver) || receiver.is_text(host.heap()) =>
        {
            return instance::iterator(host, receiver);
        }
        _ => {}
    }
    if is_collection(host.heap(), receiver) {
        match (name, args) {
            ("equals", [other]) => {
                let same_kind = [Class::List, Class::Set, Class::Map]
                    .iter()
                    .any(|class| receiver.is(host.heap(), *class) && other.is(host.heap(), *class));
                let result = if same_kind {
                    equal(host, receiver, *other)?
                } else if matches!(host.object(receiver), Some(Object::Array(_)))
                    || matches!(host.object(*other), Some(Object::Array(_)))
                {
                    return host.unsupported("comparing arrays with `equals`");
                } else {
                    java_equals(host, receiver, *other)?
                };
                return Ok(Value::Boolean(result));
            }
            ("negative", []) => return list::each_item(host, receiver, rustgroovy_runtime::negate),
            ("positive", []) => {
                return list::each_item(host, receiver, rustgroovy_runtime::plus_sign);
            }
            ("bitwiseNegate", []) => {
                return list::each_item(host, receiver, rustgroovy_runtime::bit_not);
            }
            ("and", [other])
                if receiver.is(host.heap(), Class::Set)
                    && other.is(host.heap(), Class::Iterable) =>
            {
                return dispatch(host, receiver, "intersect", args);
            }
            ("or", [other])
                if receiver.is(host.heap(), Class::Set)
                    && other.is(host.heap(), Class::Iterable) =>
            {
                return dispatch(host, receiver, "plus", args);
            }
            ("plus", [text])
                if text.is_text(host.heap()) && receiver.is(host.heap(), Class::Map) =>
            {
                return binary(host, Operator::Add, receiver, *text);
            }
            _ => {}
        }
    }
    let class = receiver.class(host.heap());
    Ok(match (name, args) {
        ("toString", []) => {
            // `LazyMap` has a `toString` of its own, which Java's maps have.
            let text = match class {
                Some(Class::LazyMap) => to_java_text(host, receiver)?,
                _ => to_text(host, receiver)?,
            };
            host.string(text)
        }
        ("equals", [other]) if receiver != Value::Null => {
            Value::Boolean(java_equals(host, receiver, *other)?)
        }
        ("is", [other]) if matches!(receiver, Value::Object(_)) => {
            Value::Boolean(receiver == *other)
        }
        ("isCase", [value]) if receiver != Value::Null => {
            Value::Boolean(is_case(host, receiver, *value)?)
        }
        ("asBoolean", []) => Value::Boolean(is_true(host, receiver)?),
        ("getClass", []) if receiver != Value::Null => return class_of(host, receiver),
        ("inspect", []) => {
            let text = inspect(host, receiver)?;
            host.string(text)
        }
        ("hashCode", []) if matches!(host.object(receiver), Some(Object::Array(_))) => {
            Value::Integer(identity(receiver))
        }
        ("hashCode", []) => Value::Integer(java_hash(host, receiver)?),
        ("compareTo", [other])
            if class.is_some_and(|class| class.extends(Class::Comparable))
                && class == other.class(host.heap()) =>
        {
            Value::Integer(compare(host, receiver, *other)?)
        }
        ("next", []) if !is_collection(host.heap(), receiver) => {
            return step(host, receiver, true);
        }
        ("previous", []) if !is_collection(host.heap(), receiver) => {
            return step(host, receiver, false);
        }
        ("asType", [Value::Class(target)]) if receiver != Value::Null => {
            return convert_as(host, receiver, *target);
        }
        _ => return Err(missing_method(host, receiver, name, args)),
    })
}

fn is_collection(heap: &Heap, value: Value) -> bool {
    value.is(heap, Class::Iterable) || value.is(heap, Class::Map) || value.is_array(heap)
}

/// `value.getClass()`
fn class_of(host: &dyn Host, value: Value) -> Result<Value> {
    match value.class(host.heap()) {
        Some(Class::Closure | Class::Script) => {
            host.unsupported("the class of a script or a closure")
        }
        Some(_) if matches!(host.object(value), Some(Object::Iterator(_))) => {
            host.unsupported("the class of an iterator")
        }
        Some(class) => Ok(Value::Class(class)),
        None => host.unsupported("the class of null"),
    }
}

/// The operator that calls this method.
fn operator(name: &str) -> Option<Operator> {
    use Operator::{
        Add, BitAnd, BitOr, BitXor, Divide, Multiply, Power, Remainder, ShiftLeft, ShiftRight,
        ShiftRightUnsigned, Subtract,
    };
    [
        Add,
        Subtract,
        Multiply,
        Divide,
        Remainder,
        Power,
        ShiftLeft,
        ShiftRight,
        ShiftRightUnsigned,
        BitAnd,
        BitOr,
        BitXor,
    ]
    .into_iter()
    .find(|op| op.method() == name)
}

/// `receiver[index]`, or `None` if Groovy has no such method.
fn index_value(host: &mut dyn Host, receiver: Value, index: Value) -> Result<Option<Value>> {
    if receiver.is(host.heap(), Class::Map) {
        let key = map::index_key(host, index)?;
        return map::get(host, receiver, key).map(Some);
    }
    if let Some(value) = index::get(host, receiver, index)? {
        return Ok(Some(value));
    }
    if index.is_text(host.heap()) {
        let name = to_text(host, index)?.to_output();
        return host.property(receiver, &name).map(Some);
    }
    Ok(None)
}

/// `receiver[index]`
pub fn get_at(host: &mut dyn Host, receiver: Value, index: Value) -> Result<Value> {
    if let (Value::Integer(n @ 0..), Some(Object::List(list))) = (index, host.object(receiver)) {
        return Ok(list.items.get(n as usize).copied().unwrap_or(Value::Null));
    }
    if let (Value::Integer(n @ 0..), Some(Object::Array(array))) = (index, host.object(receiver))
        && let Some(item) = array.items.get(n as usize)
    {
        return Ok(*item);
    }
    if is_map(host, receiver) {
        let kept = host.kept();
        let value = index_value(host, receiver, index);
        host.release(kept);
        return value.map(|value| value.unwrap_or(Value::Null));
    }
    call_method(host, receiver, "getAt", &[index])
}

/// Whether a value is a map of the library, whose items need no search for a
/// method.
fn is_map(host: &dyn Host, value: Value) -> bool {
    matches!(
        host.object(value),
        Some(Object::Map(_) | Object::MapWithDefault { .. })
    )
}

/// `receiver[index] = value`, or `false` if Groovy has no such method.
fn put_value(host: &mut dyn Host, receiver: Value, index: Value, value: Value) -> Result<bool> {
    if receiver.is(host.heap(), Class::Map) {
        let key = map::index_key(host, index)?;
        map_put(host, receiver, key, value)?;
        return Ok(true);
    }
    index::put(host, receiver, index, value)
}

/// `receiver[index] = value`
pub fn put_at(host: &mut dyn Host, receiver: Value, index: Value, value: Value) -> Result<()> {
    let class = value.class(host.heap());
    if let Value::Integer(n @ 0..) = index
        && let Some(Object::Array(array)) = host.heap_mut().object_mut(receiver)
        && class.is_some_and(|class| array.class.element().map(Class::boxed) == Some(class))
        && let Some(item) = array.items.get_mut(n as usize)
    {
        *item = value;
        return Ok(());
    }
    if is_map(host, receiver) {
        let kept = host.kept();
        let result = put_value(host, receiver, index, value);
        host.release(kept);
        return result.map(drop);
    }
    call_method(host, receiver, "putAt", &[index, value]).map(|_| ())
}

/// Reads `receiver.name`.
pub fn get_property(host: &mut dyn Host, receiver: Value, name: &str) -> Result<Value> {
    let kept = host.kept();
    let result = read_property(host, receiver, name);
    host.release(kept);
    result
}

fn read_property(host: &mut dyn Host, receiver: Value, name: &str) -> Result<Value> {
    let Some(class) = receiver.class(host.heap()) else {
        if name == "class" {
            return host.unsupported("the class of null");
        }
        return Err(Fault::null_pointer(format!(
            "Cannot get property '{name}' on null object"
        )));
    };
    if class.extends(Class::Map) {
        // Groovy only finds `isEmpty()` with a capital letter, before any key.
        if name == "Empty" {
            return dispatch(host, receiver, "isEmpty", &[]);
        }
        let key = host.string(name);
        host.keep(key);
        return map::get(host, receiver, key);
    }
    if class == Class::Closure
        && let Some(value) = closure_property(host, receiver, name)?
    {
        return Ok(value);
    }
    if name == "class" {
        return class_of(host, receiver);
    }
    if let Value::Class(class) = receiver {
        return match other_spelling(name) {
            Some(other) if !static_member(class, name) && has_property(Class::Class, &other) => {
                class::static_property(host, class, &other)
            }
            _ => class::static_property(host, class, name),
        };
    }
    if class != Class::Closure
        && let Some(other) = other_spelling(name)
        && !has_property(class, name)
        && has_property(class, &other)
    {
        return read_property(host, receiver, &other);
    }
    if let Some(value) = list::range_property(host, receiver, name)? {
        return Ok(value);
    }
    let method = match (class, name) {
        (Class::MapEntry | Class::HashNode | Class::TreeEntry, "key") => Some("getKey"),
        (Class::MapEntry | Class::HashNode | Class::TreeEntry, "value") => Some("getValue"),
        (Class::Matcher, "count") => Some("getCount"),
        (Class::Tuple2, "v1" | "v2") => {
            let at = i32::from(name == "v2");
            return get_at(host, receiver, Value::Integer(at));
        }
        (
            Class::String | Class::GStringImpl | Class::StringBuffer | Class::StringBuilder,
            "empty",
        ) => Some("isEmpty"),
        (Class::String | Class::GStringImpl, "blank") => Some("isBlank"),
        (Class::String | Class::GStringImpl, "bytes") => Some("getBytes"),
        (_, "length") if class.element().is_some() => Some("size"),
        (_, "indices") if class.element().is_some() => Some("getIndices"),
        _ if class.extends(Class::Collection) && has_property(class, name) => match name {
            "empty" => Some("isEmpty"),
            "first" => Some("getFirst"),
            "last" => Some("getLast"),
            "indices" => Some("getIndices"),
            _ => None,
        },
        _ => None,
    };
    if let Some(method) = method {
        return dispatch(host, receiver, method, &[]);
    }
    if class.is_primitive_array() && !has_property(class, name) {
        return Err(missing_property(class, name));
    }
    let is_array = class.element().is_some();
    if is_array || (class.extends(Class::Iterable) && !has_property(class, name)) {
        return property_of_items(host, receiver, name);
    }
    let has_getters = receiver.as_instance(host.heap()).is_some()
        || matches!(class, Class::BitSet | Class::File | Class::JsonBuilder)
        || matches!(host.object(receiver), Some(Object::Time(_)));
    if has_property(class, name) && has_getters {
        let getters = ["get", "is"].map(|prefix| prefix.to_owned() + &capitalized(name));
        let mut getters = getters.iter();
        let Some(getter) = getters.find(|getter| has_method(host.heap(), receiver, getter, &[]))
        else {
            if static_member(class, name) {
                return class::static_property(host, class, name);
            }
            return Err(write_only_property(class, name));
        };
        return dispatch(host, receiver, getter, &[]);
    }
    if has_property(class, name) {
        let class = class.simple_name();
        return Err(Fault::unsupported(format!("the property {class}.{name}")));
    }
    Err(missing_property(class, name))
}

/// Writes `receiver.name = value`.
pub fn set_property(host: &mut dyn Host, receiver: Value, name: &str, value: Value) -> Result<()> {
    let Some(class) = receiver.class(host.heap()) else {
        return Err(Fault::null_pointer(format!(
            "Cannot set property '{name}' on null object"
        )));
    };
    if class.extends(Class::Map) {
        let key = host.string(name);
        let kept = host.kept();
        host.keep(key);
        map_put(host, receiver, key, value)?;
        host.release(kept);
        return Ok(());
    }
    if class == Class::Closure && set_closure_property(host, receiver, name, value)? {
        return Ok(());
    }
    if matches!(host.object(receiver), Some(Object::Entry(_))) && name == "value" {
        return map::set_entry_value(host, receiver, value);
    }
    if class == Class::File && name == "text" {
        return dispatch(host, receiver, "setText", &[value]).map(|_| ());
    }
    if let (Value::Class(Class::TimeZone), "default") = (receiver, name) {
        return dispatch(host, receiver, "setDefault", &[value]).map(|_| ());
    }
    if date_format::is_old(class) && has_property(class, name) {
        let setter = "set".to_owned() + &capitalized(name);
        if has_method(host.heap(), receiver, &setter, &[value]) {
            return dispatch(host, receiver, &setter, &[value]).map(|_| ());
        }
        if class == Class::Date && matches!(name, "day" | "timezoneOffset") {
            return Err(read_only_property(class, name));
        }
    }
    if class == Class::Class || has_property(class, name) {
        return host.unsupported(&format!("setting the property {name}"));
    }
    Err(missing_property(class, name))
}

/// Converts the arguments of a call to the parameter types.
fn cast_all(host: &mut dyn Host, args: &[Value], class: Class) -> Result<Vec<Value>> {
    args.iter().map(|arg| cast(host, *arg, class)).collect()
}
