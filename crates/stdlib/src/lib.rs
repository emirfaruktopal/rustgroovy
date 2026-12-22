//! The methods and properties of built-in classes.
//!
//! Only calls that do exactly the same as in Groovy are handled here. Any other
//! call ends in [`missing_method`], which knows whether Groovy has the method.

mod callback;
mod class;
mod closure;
mod file;
mod index;
mod instance;
mod iterate;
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

pub use closure::{closure_property, method_closure, set_closure_property};
pub use file::new_file;
pub use json::new_json;
pub use pattern::{matches, new_matcher, new_pattern};
pub use printf::sprintf;

use rustgroovy_runtime::{
    Class, Fault, GString, Heap, Host, Object, Operator, Result, Value, binary, capitalized, cast,
    compare, convert_as, equal, has_method, has_property, is_case, is_true, java_equals, java_hash,
    map_put, missing_method, missing_property, step, to_java_text, to_text,
};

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
        "plus" | "leftShift" | "equals" | "hashCode" | "getClass" | "is" | "with" | "tap"
    ) || name.starts_with("each")
        || name.starts_with("get")
}

fn dispatch(host: &mut dyn Host, receiver: Value, name: &str, args: &[Value]) -> Result<Value> {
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
    let is_list = matches!(host.object(receiver), Some(Object::List(_)));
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
        let result = closure::call_with(host, receiver, *closure)?;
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
                return Ok(match receiver.is(host.heap(), Class::Map) {
                    true => *value,
                    false => Value::Null,
                });
            }
        }
        // What it returns depends on whether it has built its map yet.
        ("clone", []) if receiver.class(host.heap()) == Some(Class::LazyMap) => {
            return host.unsupported("the method LazyMap.clone()");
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
                && rustgroovy_runtime::items_of(host, receiver)?.is_empty() =>
        {
            return Err(Fault::bare("java.util.NoSuchElementException"));
        }
        ("getProperty", [property]) if receiver != Value::Null => {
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
    value.is(heap, Class::Iterable)
        || value.is(heap, Class::Map)
        || value.is(heap, Class::ObjectArray)
}

/// `value.getClass()`
fn class_of(host: &dyn Host, value: Value) -> Result<Value> {
    match value.class(host.heap()) {
        Some(Class::Closure | Class::Script) => {
            host.unsupported("the class of a script or a closure")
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
    call_method(host, receiver, "getAt", &[index])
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
        return class::static_property(host, class, name);
    }
    if let Some(value) = list::range_property(host, receiver, name)? {
        return Ok(value);
    }
    let method = match (class, name) {
        (Class::MapEntry, "key") => Some("getKey"),
        (Class::MapEntry, "value") => Some("getValue"),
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
        (Class::StringArray | Class::ObjectArray, "length") => Some("size"),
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
    let is_array = class.extends(Class::ObjectArray);
    if is_array || (class.extends(Class::Iterable) && !has_property(class, name)) {
        return map::property_of_items(host, receiver, name);
    }
    if let Some(Object::Time(_)) = host.object(receiver)
        && has_property(class, name)
    {
        let name = capitalized(name);
        let getter = format!("get{name}");
        let getter = match has_method(host.heap(), receiver, &getter, &[]) {
            true => getter,
            false => format!("is{name}"),
        };
        return dispatch(host, receiver, &getter, &[]);
    }
    let has_getters = receiver.as_instance(host.heap()).is_some()
        || matches!(class, Class::File | Class::JsonBuilder);
    if has_property(class, name) && has_getters {
        let getter = format!("get{}", capitalized(name));
        return dispatch(host, receiver, &getter, &[]);
    }
    let is_known =
        class.name() == time_format::PARSE_ERROR && matches!(name, "errorIndex" | "parsedString");
    if has_property(class, name) || is_known {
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
    if class == Class::MapEntry && name == "value" {
        map::set_entry_value(host, receiver, value);
        return Ok(());
    }
    if class == Class::File && name == "text" {
        return dispatch(host, receiver, "setText", &[value]).map(|_| ());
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
