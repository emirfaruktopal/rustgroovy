//! The text of values, as `println` and Java show it.

use crate::calendar::OldTime;
use crate::{
    Class, ClosureKind, Cursor, Heap, Host, Json, Object, Result, Text, TextBuilder, Time, Value,
    double_to_string, float_to_string,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Style {
    /// What `println` shows, such as `[a:1]`.
    Groovy,
    /// The same, but lists and maps end early once they are this long.
    Limited(usize),
    /// What Java's own `toString` returns, such as `{a=1}`.
    Java,
    /// What `inspect` returns, with strings in quotes, such as `['a':1]`.
    Inspect,
}

/// What `println` prints.
pub fn to_text(host: &mut dyn Host, value: Value) -> Result<Text> {
    if let Some(text) = value.as_string(host.heap()) {
        return Ok(text.clone());
    }
    let mut out = TextBuilder::new();
    write_to(host, value, &mut out)?;
    Ok(out.finish())
}

/// Adds what `println` prints to `out`.
pub fn write_to(host: &mut dyn Host, value: Value, out: &mut TextBuilder) -> Result<()> {
    write(host, value, out, Style::Groovy)
}

/// What `String.valueOf` returns.
pub fn to_java_text(host: &mut dyn Host, value: Value) -> Result<Text> {
    let mut out = TextBuilder::new();
    write(host, value, &mut out, Style::Java)?;
    Ok(out.finish())
}

/// What Groovy's `inspect` returns.
pub fn inspect(host: &mut dyn Host, value: Value) -> Result<Text> {
    let mut out = TextBuilder::new();
    write(host, value, &mut out, Style::Inspect)?;
    Ok(out.finish())
}

/// Adds the text of a value to `out`, but ends lists and maps early.
pub(crate) fn write_limited(
    host: &mut dyn Host,
    value: Value,
    out: &mut TextBuilder,
    limit: usize,
) -> Result<()> {
    write(host, value, out, Style::Limited(limit))
}

/// The text of a number or another value that does not contain others.
pub(crate) fn simple_text(heap: &Heap, value: Value) -> String {
    let mut out = TextBuilder::new();
    write_simple(heap, value, &mut out);
    out.finish().to_output()
}

/// Adds the text of a value, unless it contains others.
fn write_simple(heap: &Heap, value: Value, out: &mut TextBuilder) -> bool {
    match value {
        Value::Null => out.push_str("null"),
        Value::Boolean(value) => out.push_str(if value { "true" } else { "false" }),
        Value::Character(unit) => out.push_unit(unit),
        Value::Byte(n) => out.push_str(&n.to_string()),
        Value::Short(n) => out.push_str(&n.to_string()),
        Value::Integer(n) => out.push_str(&n.to_string()),
        Value::Long(n) => out.push_str(&n.to_string()),
        Value::Float(n) => out.push_str(&float_to_string(n)),
        Value::Double(n) => out.push_str(&double_to_string(n)),
        Value::Class(class) => {
            if class.is_interface() {
                out.push_str("interface ");
            } else if !class.is_primitive() {
                out.push_str("class ");
            }
            out.push_str(class.name());
        }
        Value::Script => return false,
        Value::Object(handle) => match heap.get(handle) {
            Object::String(text) => out.push_text(text),
            Object::BigInteger(n) => out.push_str(&n.to_string()),
            Object::BigDecimal(n) => out.push_str(&n.to_string()),
            Object::Buffer(buffer) => out.push_text(&buffer.text.clone().finish()),
            Object::Pattern(regex) => {
                out.push_text(&Text::from_units(regex.pattern().iter().copied()));
            }
            Object::File(path) => out.push_str(path),
            Object::BitSet(bits) => out.push_str(&bits.to_string()),
            Object::Time(Time::Moment(millis)) => match heap.default_zone() {
                Ok(zone) => out.push_str(&OldTime::new(*millis, &zone).to_string()),
                Err(_) => return false,
            },
            Object::Time(
                Time::Formatter(_) | Time::Zone(_) | Time::DateFormat(_) | Time::Calendar(_),
            ) => {
                return false;
            }
            Object::Time(time) => {
                out.push_str(&time.to_string());
            }
            _ => return false,
        },
    }
    true
}

fn write(host: &mut dyn Host, value: Value, out: &mut TextBuilder, style: Style) -> Result<()> {
    if style == Style::Inspect {
        let quoted = match host.object(value) {
            Some(Object::String(text)) => Some((text.clone(), b'\'')),
            Some(Object::Buffer(buffer)) => Some((buffer.text.clone().finish(), b'"')),
            Some(Object::GString(_)) => Some((to_text(host, value)?, b'"')),
            _ => None,
        };
        if let Some((text, quote)) = quoted {
            write_quoted(&text, quote, out);
            return Ok(());
        }
    }
    if write_simple(host.heap(), value, out) {
        return Ok(());
    }
    host.check_stack()?;
    let Some(object) = host.object(value) else {
        let name = host.script_class().to_owned();
        out.push_str(&format!("{name}@1"));
        return Ok(());
    };
    match object {
        Object::GString(string) => {
            let (texts, values) = (string.texts.clone(), string.values.clone());
            out.push_text(&texts[0]);
            for (value, text) in values.into_iter().zip(&texts[1..]) {
                let value = lazy_value(host, value)?;
                write(host, value, out, Style::Groovy)?;
                out.push_text(text);
            }
        }
        Object::List(_) | Object::SubList(_) | Object::Set(_) | Object::View(_) => {
            write_items(host, value, out, style)?;
        }
        Object::Array(array) if style == Style::Java => {
            let name = array.class.name();
            out.push_str(&format!("{name}@{:x}", identity(value)));
        }
        Object::Array(array) if array.class.element() == Some(Class::PrimitiveChar) => {
            for item in &array.items {
                if let Value::Character(unit) = item {
                    out.push_unit(*unit);
                }
            }
        }
        Object::Array(_) => write_items(host, value, out, style)?,
        Object::Map(_) | Object::MapWithDefault { .. } => write_map(host, value, out, style)?,
        Object::Entry(entry) => {
            let key = entry.key;
            let value = entry_value(host.heap(), value);
            write(host, key, out, Style::Java)?;
            out.push_str("=");
            write(host, value, out, Style::Java)?;
        }
        Object::Range(range) => {
            let range = range.clone();
            let left = if range.exclude_from { "<.." } else { ".." };
            let style = if style == Style::Inspect {
                style
            } else {
                Style::Java
            };
            write(host, range.from, out, style)?;
            out.push_str(left);
            if range.exclude_to {
                out.push_str("<");
            }
            write(host, range.to, out, style)?;
        }
        Object::Closure(closure) => {
            let name = match &closure.kind {
                &ClosureKind::Proxy(_, inner) => return write(host, inner, out, style),
                ClosureKind::Code { index, .. } => host.closure_class(*index),
                ClosureKind::Curried { .. } => {
                    "org.codehaus.groovy.runtime.CurriedClosure".to_owned()
                }
                ClosureKind::Composed(..) => {
                    "org.codehaus.groovy.runtime.ComposedClosure".to_owned()
                }
                ClosureKind::Method(..) => "org.codehaus.groovy.runtime.MethodClosure".to_owned(),
                ClosureKind::Memoized(..) => {
                    "org.codehaus.groovy.runtime.memoize.Memoize$MemoizeFunction".to_owned()
                }
                ClosureKind::Trampoline(_) => "groovy.lang.TrampolineClosure".to_owned(),
            };
            out.push_str(&format!("{name}@{:x}", identity(value)));
        }
        Object::Instance(_)
            if style != Style::Java
                && let Some(kind) = host.heap().java_collection(value) =>
        {
            let kept = host.kept();
            if kind == Class::Map {
                let copy = host.copy_java(value)?;
                write_map(host, copy, out, style)?;
            } else {
                write_items(host, value, out, style)?;
            }
            host.release(kept);
        }
        Object::Instance(_) | Object::Json(Json::Builder(..)) => {
            let text = host.invoke(value, "toString", &[])?;
            host.keep(text);
            write(host, text, out, Style::Java)?;
        }
        Object::Iterator(_) => return host.unsupported("the text of an iterator"),
        Object::Matcher(_) => return host.unsupported("the text of a matcher"),
        Object::Writer(_) => return host.unsupported("the text of a writer"),
        Object::Json(_) => return host.unsupported("the text of this JSON object"),
        Object::Time(time) => {
            let class = time.class().name();
            // The text of a date is only missing without a time zone.
            host.heap().default_zone()?;
            return host.unsupported(&format!("the text of an object of {class}"));
        }
        Object::MetaClass { .. } => return host.unsupported("the text of a metaclass"),
        Object::Variable(_) => unreachable!("shared variables are no values"),
        Object::String(_)
        | Object::BigInteger(_)
        | Object::BigDecimal(_)
        | Object::Buffer(_)
        | Object::Pattern(_)
        | Object::BitSet(_)
        | Object::File(_) => unreachable!("these are simple"),
    }
    Ok(())
}

/// Adds a string in quotes, with the characters escaped that `inspect` escapes.
fn write_quoted(text: &Text, quote: u8, out: &mut TextBuilder) {
    let (quote, backslash) = (u16::from(quote), u16::from(b'\\'));
    out.push_unit(quote);
    for unit in text.units() {
        let escaped = match unit {
            0x0a => b'n'.into(),
            0x0d => b'r'.into(),
            0x09 => b't'.into(),
            0x0c => b'f'.into(),
            _ if unit == quote || unit == backslash => unit,
            _ => {
                out.push_unit(unit);
                continue;
            }
        };
        out.push_unit(backslash);
        out.push_unit(escaped);
    }
    out.push_unit(quote);
}

/// Calls a closure that was embedded into a string.
fn lazy_value(host: &mut dyn Host, value: Value) -> Result<Value> {
    let Some(closure) = value
        .as_closure(host.heap())
        .filter(|closure| !matches!(closure.kind, ClosureKind::Proxy(..)))
    else {
        return Ok(value);
    };
    match closure.max_params {
        0 => host.call(value, &[]),
        _ => host.unsupported("closures with parameters in strings"),
    }
}

/// Replaces the hash code that Java derives from the place in memory.
pub fn identity(value: Value) -> i32 {
    match value {
        Value::Object(handle) => handle.number().wrapping_mul(0x0101_4a35) & 0x7fff_ffff,
        Value::Class(class) => {
            let units = class.name().bytes();
            units.fold(7, |hash: i32, unit| {
                hash.wrapping_mul(31).wrapping_add(unit.into())
            }) & 0x7fff_ffff
        }
        _ => 1,
    }
}

/// The current value of a map entry.
pub fn entry_value(heap: &Heap, entry: Value) -> Value {
    let Some(Object::Entry(entry)) = heap.object(entry) else {
        return Value::Null;
    };
    let current = heap
        .table(entry.map)
        .and_then(|table| table.value(entry.id));
    current.unwrap_or(entry.value)
}

fn limit_left(style: Style, used: usize) -> Style {
    match style {
        Style::Limited(limit) => Style::Limited(limit.saturating_sub(used)),
        _ => style,
    }
}

/// Adds the separator before an item. Returns false if the text gets too long.
fn separate(out: &mut TextBuilder, first: &mut bool, style: Style) -> bool {
    if !std::mem::replace(first, false) {
        out.push_str(", ");
    }
    if let Style::Limited(limit) = style
        && out.len() > limit
    {
        out.push_str("...");
        return false;
    }
    true
}

fn write_items(
    host: &mut dyn Host,
    collection: Value,
    out: &mut TextBuilder,
    style: Style,
) -> Result<()> {
    let mut inner = TextBuilder::new();
    inner.push_str("[");
    let mut items = Cursor::new(host, collection)?;
    let mut first = true;
    while let Some(item) = items.next(host)? {
        if !separate(&mut inner, &mut first, style) {
            break;
        }
        if item == collection {
            inner.push_str("(this Collection)");
        } else {
            let style = limit_left(style, inner.len());
            write(host, item, &mut inner, style)?;
        }
    }
    inner.push_str("]");
    out.push_text(&inner.finish());
    Ok(())
}

fn write_map(host: &mut dyn Host, map: Value, out: &mut TextBuilder, style: Style) -> Result<()> {
    let java = style == Style::Java;
    let mut inner = TextBuilder::new();
    inner.push_str(if java { "{" } else { "[" });
    let mut entries = Cursor::new(host, map)?;
    let mut first = true;
    while let Some(entry) = entries.next(host)? {
        if !separate(&mut inner, &mut first, style) {
            break;
        }
        let Some(Object::Entry(entry)) = host.object(entry) else {
            unreachable!("maps have entries")
        };
        let parts = [entry.key, entry.value];
        for (index, part) in parts.into_iter().enumerate() {
            if index == 1 {
                inner.push_str(if java { "=" } else { ":" });
            }
            if part == map {
                inner.push_str("(this Map)");
            } else {
                let style = limit_left(style, inner.len());
                write(host, part, &mut inner, style)?;
            }
        }
    }
    if first && !java {
        inner.push_str(":");
    }
    inner.push_str(if java { "}" } else { "]" });
    out.push_text(&inner.finish());
    Ok(())
}

/// The name of the class of a value, also for closures and the script.
pub fn class_name(host: &dyn Host, value: Value) -> String {
    match value.class(host.heap()) {
        None => "null".to_owned(),
        Some(Class::Script) => host.script_class().to_owned(),
        Some(Class::Closure) => match value.as_closure(host.heap()).map(|closure| &closure.kind) {
            Some(ClosureKind::Code { index, .. }) => host.closure_class(*index),
            _ => Class::Closure.name().to_owned(),
        },
        Some(class) => class.name().to_owned(),
    }
}
