//! What objects of script classes, exceptions and iterators can do without a
//! method of the script.

use rustgroovy_runtime::{
    Class, Cursor, Fault, Host, Object, Result, Value, default_text, identity, missing_method,
    throwable_parts, to_text,
};

/// Calls a method of an object, or returns `None` if there is no such method
/// that works differently from other values.
pub(crate) fn call(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    if throwable_parts(host, receiver).is_some()
        && let Some(value) = call_on_throwable(host, receiver, name, args)?
    {
        return Ok(Some(value));
    }
    let Some(class) = receiver.class(host.heap()) else {
        return Ok(None);
    };
    if class.is_enum()
        && let Some(value) = call_on_enum(host, receiver, name, args)?
    {
        return Ok(Some(value));
    }
    Ok(Some(match (name, args) {
        ("toString", []) => {
            let text = default_text(host, receiver)?;
            host.string(text)
        }
        ("equals", [other]) => Value::Boolean(receiver == *other),
        ("hashCode", []) => Value::Integer(identity(receiver)),
        ("isCase", [value]) => host.invoke(receiver, "equals", &[*value])?,
        ("asBoolean", []) if class.extends(Class::iterator()) => {
            host.invoke(receiver, "hasNext", &[])?
        }
        ("asBoolean", []) => Value::Boolean(true),
        ("iterator", []) if class.extends(Class::iterator()) => receiver,
        ("iterator", []) => host
            .heap_mut()
            .allocate(Object::Iterator(Cursor::once(receiver))),
        ("next" | "previous" | "negative" | "positive" | "bitwiseNegate", []) => {
            return Err(missing_method(host, receiver, name, args));
        }
        _ => return Ok(None),
    }))
}

fn call_on_throwable(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let Some((message, cause)) = throwable_parts(host, receiver) else {
        return Ok(None);
    };
    Ok(Some(match (name, args) {
        ("getMessage", []) => message,
        ("getLocalizedMessage", []) => host.invoke(receiver, "getMessage", &[])?,
        ("getCause", []) => {
            // The cause has the message after these words.
            if let Value::Null = cause
                && is_parse_error(host, receiver)
                && to_text(host, message)?
                    .to_output()
                    .contains("could not be parsed: ")
            {
                return host.unsupported("the cause of a DateTimeParseException");
            }
            cause
        }
        ("getProperty", [])
            if let Some(instance) = receiver.as_instance(host.heap())
                && instance.class.name() == "groovy.lang.MissingPropertyException" =>
        {
            instance.fields.get(2).copied().unwrap_or(Value::Null)
        }
        ("initCause", [new]) if new.is(host.heap(), throwable()) || *new == Value::Null => {
            if cause != Value::Null {
                // shortcut: Java also refuses this if the cause was null from
                // the start, which is not remembered here.
                let text = rustgroovy_runtime::to_text(host, *new)?.to_output();
                let message = match new {
                    Value::Null => "Can't overwrite cause with a null".to_owned(),
                    _ => format!("Can't overwrite cause with {text}"),
                };
                return Err(Fault::exception("java.lang.IllegalStateException", message));
            }
            if receiver == *new {
                return Err(Fault::illegal_argument("Self-causation not permitted"));
            }
            if let Some(Object::Instance(instance)) = host.heap_mut().object_mut(receiver) {
                instance.fields[1] = *new;
            }
            receiver
        }
        _ => return Ok(None),
    }))
}

fn is_parse_error(host: &dyn Host, value: Value) -> bool {
    let class = value.class(host.heap());
    class.is_some_and(|class| class.name() == crate::time_format::PARSE_ERROR)
}

fn throwable() -> Class {
    Class::find("java.lang.Throwable").unwrap_or(Class::Object)
}

fn call_on_enum(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let parts = |value: Value| {
        let constant = value.as_instance(host.heap())?;
        let class = enum_class(constant.class)?;
        match constant.fields[..] {
            [name, Value::Integer(ordinal), ..] => Some((class, name, ordinal)),
            _ => None,
        }
    };
    let Some((class, constant, ordinal)) = parts(receiver) else {
        return Ok(None);
    };
    Ok(Some(match (name, args) {
        ("name", []) => constant,
        ("ordinal", []) => Value::Integer(ordinal),
        ("getDeclaringClass", []) => Value::Class(class),
        ("compareTo", [other])
            if let Some((other_class, _, other)) = parts(*other)
                && class == other_class =>
        {
            Value::Integer(ordinal - other)
        }
        ("next" | "previous", []) => {
            let constants = host.invoke(Value::Class(class), "values", &[])?;
            host.keep(constants);
            let constants = rustgroovy_runtime::items_of(host, constants)?;
            let count = constants.len();
            let step = if name == "next" { 1 } else { count - 1 };
            constants[(ordinal as usize + step) % count]
        }
        _ => return Ok(None),
    }))
}

/// The enum that the class of a constant belongs to.
fn enum_class(class: Class) -> Option<Class> {
    match class.superclass() {
        Some(above) if above.is_enum() => enum_class(above),
        _ => Some(class),
    }
}

/// Calls a method of what `iterator()` returned.
pub(crate) fn call_iterator(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let Some(Object::Iterator(cursor)) = host.object(receiver) else {
        return Ok(None);
    };
    let mut cursor = cursor.clone();
    Ok(Some(match (name, args) {
        ("hasNext", []) => Value::Boolean(cursor.has_next(host)?),
        ("next", []) => {
            let item = cursor.next(host)?;
            let source = cursor.source();
            if let Some(Object::Iterator(old)) = host.heap_mut().object_mut(receiver) {
                *old = cursor;
            }
            match item {
                Some(item) => item,
                None => {
                    let class = "java.util.NoSuchElementException";
                    return Err(match host.object(source) {
                        Some(Object::Array(array)) if !array.class.is_primitive_array() => {
                            let size = array.items.len();
                            let message = format!("Index {size} out of bounds for length {size}");
                            Fault::exception(class, message)
                        }
                        _ => Fault::bare(class),
                    });
                }
            }
        }
        ("iterator", []) => receiver,
        // Only a `ListIterator` has these.
        ("hasPrevious" | "previous" | "nextIndex" | "previousIndex", []) => {
            return host.unsupported(&format!("the method Iterator.{name}()"));
        }
        _ => return Ok(None),
    }))
}

/// `value.iterator()` for a value of a library.
pub(crate) fn iterator(host: &mut dyn Host, value: Value) -> Result<Value> {
    let cursor = Cursor::new(host, value)?;
    Ok(host.heap_mut().allocate(Object::Iterator(cursor)))
}
