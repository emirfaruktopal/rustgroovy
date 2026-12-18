//! What objects of script classes and exceptions do if their class does not
//! say otherwise.

use crate::{Class, Host, Result, Text, TextBuilder, Value, identity, write_to};

/// The message and the cause of an exception.
pub fn throwable_parts(host: &dyn Host, value: Value) -> Option<(Value, Value)> {
    let instance = value.as_instance(host.heap())?;
    match instance.fields[..] {
        [message, cause, ..] if instance.class.is_throwable() => Some((message, cause)),
        _ => None,
    }
}

/// What `toString` returns unless a class replaces it.
pub fn default_text(host: &mut dyn Host, value: Value) -> Result<Text> {
    let class = value.class(host.heap()).unwrap_or(Class::Object);
    let mut out = TextBuilder::new();
    if class.is_enum() {
        let name = value.as_instance(host.heap()).map(|enum_| enum_.fields[0]);
        write_to(host, name.unwrap_or(Value::Null), &mut out)?;
        return Ok(out.finish());
    }
    out.push_str(class.name());
    if class.is_throwable() {
        let message = host.invoke(value, "getLocalizedMessage", &[])?;
        host.keep(message);
        if message != Value::Null {
            out.push_str(": ");
            write_to(host, message, &mut out)?;
        }
        return Ok(out.finish());
    }
    let hash = match host.invoke(value, "hashCode", &[])? {
        Value::Integer(hash) => hash,
        _ => identity(value),
    };
    out.push_str(&format!("@{hash:x}"));
    Ok(out.finish())
}
