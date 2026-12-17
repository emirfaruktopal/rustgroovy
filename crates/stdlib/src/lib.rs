//! The methods and properties of built-in classes.
//!
//! Only calls that do exactly the same as in Groovy are handled here. Any other
//! call ends in [`missing_method`], which knows whether Groovy has the method.

mod class;
mod number;
mod string;

pub use string::slice;

use rustgroovy_runtime::{
    Class, Fault, Heap, Operator, Result, Value, binary, cast, compare, convert_as, has_property,
    java_equals, java_hash, missing_method, missing_property, step,
};

/// Calls a method on a value.
pub fn call_method(heap: &mut Heap, receiver: Value, name: &str, args: &[Value]) -> Result<Value> {
    let result = match receiver {
        Value::Null => None,
        Value::Class(class) => return class::call_static(heap, class, name, args),
        _ if receiver.is_text(heap) => string::call(heap, receiver, name, args)?,
        Value::Boolean(_) => None,
        Value::Character(unit) => string::call_on_character(unit, name, args),
        _ => number::call(heap, receiver, name, args)?,
    };
    match result {
        Some(value) => Ok(value),
        None => call_on_any(heap, receiver, name, args),
    }
}

/// Methods that every value has.
fn call_on_any(heap: &mut Heap, receiver: Value, name: &str, args: &[Value]) -> Result<Value> {
    if receiver == Value::Null && name == "hashCode" {
        return Err(Fault::null_pointer(
            "Cannot invoke method hashCode() on null object",
        ));
    }
    if let ("getAt", [arg]) = (name, args)
        && let Some(property) = arg.as_string(heap)
    {
        let property = property.to_output();
        return get_property(heap, receiver, &property);
    }
    if let [arg] = args
        && let Some(op) = operator(name)
    {
        return binary(heap, op, receiver, *arg);
    }
    let class = receiver.class(heap);
    Ok(match (name, args) {
        ("toString", []) => {
            let text = receiver.to_text(heap);
            heap.string(text)
        }
        ("equals", [other]) => Value::Boolean(java_equals(heap, receiver, *other)),
        ("asBoolean", []) => Value::Boolean(receiver.is_true(heap)),
        ("getClass", []) if let Some(class) = class => Value::Class(class),
        ("hashCode", []) if let Some(hash) = java_hash(heap, receiver) => Value::Integer(hash),
        ("compareTo", [other]) if class.is_some() && class == other.class(heap) => {
            Value::Integer(compare(heap, receiver, *other)?)
        }
        ("next", []) => return step(heap, receiver, true),
        ("previous", []) => return step(heap, receiver, false),
        ("asType", [Value::Class(target)]) if receiver != Value::Null => {
            return convert_as(heap, receiver, *target);
        }
        _ => return Err(missing_method(heap, receiver, name, args)),
    })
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

/// Reads `receiver.name`.
pub fn get_property(heap: &mut Heap, receiver: Value, name: &str) -> Result<Value> {
    let Some(class) = receiver.class(heap) else {
        if name == "class" {
            return Err(Fault::unsupported("the class of null"));
        }
        return Err(Fault::null_pointer(format!(
            "Cannot get property '{name}' on null object"
        )));
    };
    if name == "class" {
        return Ok(Value::Class(class));
    }
    if let Value::Class(class) = receiver {
        return class::static_property(heap, class, name);
    }
    if has_property(class, name) {
        let class = class.simple_name();
        return Err(Fault::unsupported(format!("the property {class}.{name}")));
    }
    Err(missing_property(class, name))
}

/// Writes `receiver.name = value`. Nothing here has properties that can be
/// written, so this finds the right fault.
pub fn set_property(heap: &Heap, receiver: Value, name: &str) -> Box<Fault> {
    match receiver.class(heap) {
        None => Fault::null_pointer(format!("Cannot set property '{name}' on null object")),
        Some(class) if class == Class::Class || has_property(class, name) => {
            Fault::unsupported(format!("setting the property {name}"))
        }
        Some(class) => missing_property(class, name),
    }
}

/// Converts the arguments of a call to the parameter types.
fn cast_all(heap: &mut Heap, args: &[Value], class: Class) -> Result<Vec<Value>> {
    args.iter().map(|arg| cast(heap, *arg, class)).collect()
}
