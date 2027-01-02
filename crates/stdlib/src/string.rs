use rustgroovy_runtime::{
    Array, Class, ClosureKind, Fault, Host, MAX_LENGTH, Object, Operator, Result, Text,
    TextBuilder, Value, binary, is_true, parse_number, to_java_text, to_text,
};

use crate::callback::{is_closure, max_params};
use crate::index;
use crate::pattern::{call_on_text, string_array};

/// Calls a method on a string, or returns `None` if it is not implemented.
pub(crate) fn call(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let text = to_text(host, receiver)?;
    if name == "getBytes" {
        return bytes(host, &text, args);
    }
    if let Some(value) = more(host, receiver, &text, name, args)? {
        return Ok(Some(value));
    }
    let result = match args {
        [] => without_args(host, receiver, &text, name)?,
        [arg] if arg.is_text(host.heap()) => {
            let arg = to_text(host, *arg)?;
            with_text(host, receiver, &text, name, &arg)
        }
        [Value::Integer(n)] => with_number(host, &text, name, *n)?,
        [a, b] if a.is_text(host.heap()) && b.is_text(host.heap()) => {
            let (a, b) = (to_text(host, *a)?, to_text(host, *b)?);
            match name {
                "replace" => Some(host.string(replace(&text, &a, &b))),
                _ => None,
            }
        }
        [a, Value::Integer(n)] if a.is_text(host.heap()) => {
            let a = to_text(host, *a)?;
            let from = (*n).max(0) as usize;
            match name {
                "indexOf" => Some(index(text.find(&a, from.min(text.len())))),
                "lastIndexOf" if *n < 0 => Some(Value::Integer(-1)),
                "lastIndexOf" => Some(index(text.rfind(&a, from))),
                "startsWith" => {
                    let fits = *n >= 0 && from <= text.len() && text.matches_at(&a, from);
                    Some(Value::Boolean(fits))
                }
                _ => None,
            }
        }
        [Value::Integer(n), b] if b.is_text(host.heap()) => {
            let padding = to_text(host, *b)?;
            pad(host, &text, name, *n, &padding)?
        }
        // The locales that exist here change letters in the same way.
        [locale]
            if matches!(name, "toUpperCase" | "toLowerCase")
                && locale.is(host.heap(), Class::Locale) =>
        {
            return without_args(host, receiver, &text, name);
        }
        [Value::Character(a), Value::Character(b)] if name == "replace" => {
            let units = text.units().map(|unit| if unit == *a { *b } else { unit });
            Some(host.string(Text::from_units(units)))
        }
        [Value::Integer(from), Value::Integer(to)]
            if matches!(name, "substring" | "subSequence") =>
        {
            Some(host.string(substring(&text, (*from).into(), (*to).into())?))
        }
        _ => None,
    };
    Ok(result)
}

fn without_args(
    host: &mut dyn Host,
    receiver: Value,
    text: &Text,
    name: &str,
) -> Result<Option<Value>> {
    let number = match name {
        "toInteger" | "isInteger" => Some(Class::Integer),
        "toLong" | "isLong" => Some(Class::Long),
        "toShort" => Some(Class::Short),
        "toFloat" | "isFloat" => Some(Class::Float),
        "toDouble" | "isDouble" => Some(Class::Double),
        "toBigInteger" | "isBigInteger" => Some(Class::BigInteger),
        "toBigDecimal" | "isBigDecimal" | "isNumber" => Some(Class::BigDecimal),
        _ => None,
    };
    if let Some(class) = number {
        let parsed = parse_number(host.heap_mut(), text, class);
        if name.starts_with("to") {
            return parsed.map(Some);
        }
        return match parsed {
            Ok(_) => Ok(Some(Value::Boolean(true))),
            Err(fault) => match *fault {
                Fault::Unsupported(_) if !is_ascii(text) || hexadecimal(text) => Err(fault),
                _ => Ok(Some(Value::Boolean(false))),
            },
        };
    }
    Ok(Some(match name {
        "length" | "size" => Value::Integer(text.len() as i32),
        "isEmpty" => Value::Boolean(text.is_empty()),
        "toString" if receiver.as_string(host.heap()).is_some() => receiver,
        "toUpperCase" | "toLowerCase" => {
            let unicode = text.to_unicode().ok_or_else(unpaired_surrogates)?;
            host.string(if name == "toUpperCase" {
                unicode.to_uppercase()
            } else {
                unicode.to_lowercase()
            })
        }
        "trim" => {
            let units: Vec<u16> = text.units().collect();
            let is_text = |unit: &u16| *unit > 0x20;
            let start = units.iter().position(is_text).unwrap_or(units.len());
            let end = units.iter().rposition(is_text).map_or(start, |at| at + 1);
            host.string(text.slice(start, end))
        }
        "reverse" => {
            let text = reversed(text)?;
            host.string(text)
        }
        "capitalize" | "uncapitalize" => {
            let Some(first) = text.units().next() else {
                return Ok(Some(host.string("")));
            };
            let first = char::from_u32(first.into());
            let changed = match first {
                Some(c) if name == "capitalize" => c.to_uppercase().collect(),
                Some(c) => c.to_lowercase().collect(),
                None => vec![],
            };
            let [changed] = changed[..] else {
                return Err(Fault::unsupported("changing the case of this character"));
            };
            let mut builder = TextBuilder::new();
            builder.push_str(changed.encode_utf8(&mut [0; 4]));
            builder.push_text(&text.slice(1, text.len()));
            host.string(builder.finish())
        }
        _ => return Ok(None),
    }))
}

fn with_text(
    host: &mut dyn Host,
    receiver: Value,
    text: &Text,
    name: &str,
    arg: &Text,
) -> Option<Value> {
    Some(match name {
        "contains" => Value::Boolean(text.find(arg, 0).is_some()),
        "startsWith" => Value::Boolean(text.matches_at(arg, 0)),
        "endsWith" => {
            let start = text.len().checked_sub(arg.len());
            Value::Boolean(start.is_some_and(|at| text.matches_at(arg, at)))
        }
        "indexOf" => index(text.find(arg, 0)),
        "lastIndexOf" => index(text.rfind(arg, text.len())),
        "concat" => {
            let mut builder = TextBuilder::new();
            builder.push_text(text);
            builder.push_text(arg);
            host.string(builder.finish())
        }
        "compareTo" if receiver.as_string(host.heap()).is_some() => {
            Value::Integer(text.java_compare(arg))
        }
        "equalsIgnoreCase" if is_ascii(text) && is_ascii(arg) => {
            let lower = |text: &Text| -> Vec<u16> {
                let units = text.units();
                units
                    .map(|unit| (unit as u8).to_ascii_lowercase().into())
                    .collect()
            };
            Value::Boolean(lower(text) == lower(arg))
        }
        "count" => {
            let mut count = 0;
            let mut from = 0;
            while let Some(at) = text.find(arg, from)
                && at >= count
            {
                count += 1;
                from = at + 1;
                if from > text.len() {
                    break;
                }
            }
            Value::Integer(count as i32)
        }
        _ => return None,
    })
}

fn with_number(host: &mut dyn Host, text: &Text, name: &str, n: i32) -> Result<Option<Value>> {
    let length = text.len();
    let count = usize::try_from(n).unwrap_or(0).min(length);
    Ok(Some(match name {
        "charAt" => {
            if n < 0 || n as usize >= length {
                return Err(out_of_bounds(format!(
                    "Index {n} out of bounds for length {length}"
                )));
            }
            Value::Character(text.unit(n as usize))
        }
        "substring" => host.string(substring(text, n.into(), length as i64)?),
        "take" => host.string(text.slice(0, count)),
        "drop" => host.string(text.slice(count, length)),
        "repeat" => {
            if n < 0 {
                let message = format!("count is negative: {n}");
                return Err(Fault::exception(
                    "java.lang.IllegalArgumentException",
                    message,
                ));
            }
            let text = host.string(text.clone());
            return binary(host, Operator::Multiply, text, Value::Integer(n)).map(Some);
        }
        _ => return pad(host, text, name, n, &Text::from(" ")),
    }))
}

/// The encodings that are known here.
enum Charset {
    Utf8,
    Latin1,
    Ascii,
}

/// The encoding with this name.
fn charset(host: &mut dyn Host, name: Value) -> Result<Charset> {
    let name = to_text(host, name)?.to_output();
    match &name.to_ascii_uppercase()[..] {
        "UTF-8" | "UTF8" => Ok(Charset::Utf8),
        "ISO-8859-1" | "ISO8859_1" | "LATIN1" => Ok(Charset::Latin1),
        "US-ASCII" | "ASCII" => Ok(Charset::Ascii),
        _ => host.unsupported(&format!("the encoding {name}")),
    }
}

/// `text.getBytes()` and `text.getBytes(name)`
fn bytes(host: &mut dyn Host, text: &Text, args: &[Value]) -> Result<Option<Value>> {
    let charset = match args {
        [] => Charset::Utf8,
        [name] if name.is_text(host.heap()) => charset(host, *name)?,
        _ => return host.unsupported("String.getBytes() with these arguments"),
    };
    let units = char::decode_utf16(text.units()).map(|unit| unit.unwrap_or('?'));
    let bytes: Vec<u8> = match charset {
        Charset::Utf8 => units.collect::<String>().into_bytes(),
        Charset::Latin1 => units.map(|c| u8::try_from(c).unwrap_or(b'?')).collect(),
        Charset::Ascii => units
            .map(|c| if c.is_ascii() { c as u8 } else { b'?' })
            .collect(),
    };
    let array = Array {
        class: Class::PrimitiveByte.array_of().expect("an array class"),
        items: bytes
            .into_iter()
            .map(|byte| Value::Byte(byte as i8))
            .collect(),
    };
    Ok(Some(host.heap_mut().allocate(Object::Array(array))))
}

/// `new String(args)`
pub(crate) fn new(host: &mut dyn Host, args: &[Value]) -> Result<Option<Value>> {
    let (first, rest) = match args {
        [] => return Ok(Some(host.string(""))),
        [first, rest @ ..] => (*first, rest),
    };
    let is_buffer = matches!(host.object(first), Some(Object::Buffer(_)));
    if (first.is_text(host.heap()) || is_buffer) && rest.is_empty() {
        let text = to_text(host, first)?;
        return Ok(Some(host.string(text)));
    }
    let Some(Object::Array(array)) = host.object(first) else {
        return Ok(None);
    };
    let (element, items) = (array.class.element(), array.items.clone());
    let (items, name) = match rest {
        [] => (items, None),
        [name] if name.is_text(host.heap()) => (items, Some(*name)),
        [Value::Integer(from), Value::Integer(len)] => {
            let range = usize::try_from(*from).ok().zip(usize::try_from(*len).ok());
            let part = range.and_then(|(from, len)| items.get(from..)?.get(..len));
            match part {
                Some(part) => (part.to_vec(), None),
                None => return host.unsupported("a part outside of an array"),
            }
        }
        _ => return Ok(None),
    };
    if element == Some(Class::PrimitiveChar) && name.is_none() {
        let units = items.iter().filter_map(|item| match item {
            Value::Character(unit) => Some(*unit),
            _ => None,
        });
        return Ok(Some(host.string(Text::from_units(units))));
    }
    if element != Some(Class::PrimitiveByte) {
        return Ok(None);
    }
    let charset = match name {
        Some(name) => charset(host, name)?,
        None => Charset::Utf8,
    };
    let bytes: Vec<u8> = items
        .iter()
        .filter_map(|item| match item {
            Value::Byte(byte) => Some(*byte as u8),
            _ => None,
        })
        .collect();
    let text = match charset {
        Charset::Latin1 => Text::from_units(bytes.into_iter().map(u16::from)),
        Charset::Ascii => Text::from_units(bytes.into_iter().map(|byte| match byte {
            0..=127 => byte.into(),
            _ => 0xfffd,
        })),
        Charset::Utf8 => match std::str::from_utf8(&bytes) {
            Ok(text) => Text::from(text),
            // Java and Rust replace them in different ways.
            Err(_) => return host.unsupported("bytes that are not valid UTF-8"),
        },
    };
    Ok(Some(host.string(text)))
}

/// Adds padding until the string has `width` characters.
fn pad(
    host: &mut dyn Host,
    text: &Text,
    name: &str,
    width: i32,
    padding: &Text,
) -> Result<Option<Value>> {
    let missing = usize::try_from(width)
        .unwrap_or(0)
        .saturating_sub(text.len());
    let (left, right) = match name {
        "padLeft" => (missing, 0),
        "padRight" => (0, missing),
        "center" => (missing / 2, missing - missing / 2),
        _ => return Ok(None),
    };
    if missing > 0 && padding.is_empty() {
        return Ok(None);
    }
    if missing > MAX_LENGTH {
        return host.unsupported("strings this long");
    }
    let mut builder = TextBuilder::new();
    let fill = |builder: &mut TextBuilder, count| {
        let units = (0..padding.len()).map(|at| padding.unit(at));
        units
            .cycle()
            .take(count)
            .for_each(|unit| builder.push_unit(unit));
    };
    fill(&mut builder, left);
    builder.push_text(text);
    fill(&mut builder, right);
    Ok(Some(host.string(builder.finish())))
}

/// The text backwards, without splitting surrogate pairs.
pub(crate) fn reversed(text: &Text) -> Result<Text> {
    let unicode = text.to_unicode().ok_or_else(unpaired_surrogates)?;
    Ok(Text::from(
        unicode.chars().rev().collect::<String>().as_str(),
    ))
}

/// Checks the bounds like Java.
pub(crate) fn substring(text: &Text, from: i64, to: i64) -> Result<Text> {
    let length = text.len();
    if from < 0 || from > to || to > length as i64 {
        return Err(out_of_bounds(format!(
            "Range [{from}, {to}) out of bounds for length {length}"
        )));
    }
    Ok(text.slice(from as usize, to as usize))
}

fn replace(text: &Text, old: &Text, new: &Text) -> Text {
    let mut builder = TextBuilder::new();
    let mut copied = 0;
    let mut from = 0;
    while let Some(at) = text.find(old, from) {
        builder.push_text(&text.slice(copied, at));
        builder.push_text(new);
        copied = at + old.len();
        // An empty string is found between all characters.
        from = copied + usize::from(old.is_empty());
        if from > text.len() {
            break;
        }
    }
    builder.push_text(&text.slice(copied, text.len()));
    builder.finish()
}

fn index(at: Option<usize>) -> Value {
    Value::Integer(at.map_or(-1, |at| at as i32))
}

fn out_of_bounds(message: String) -> Box<Fault> {
    Fault::exception("java.lang.StringIndexOutOfBoundsException", message)
}

fn unpaired_surrogates() -> Box<Fault> {
    Fault::unsupported("this method on strings with half of a surrogate pair")
}

fn is_ascii(text: &Text) -> bool {
    text.units().all(|unit| unit < 0x80)
}

fn hexadecimal(text: &Text) -> bool {
    text.units().any(|unit| matches!(unit, 0x78 | 0x58))
}

/// Calls a method on a character, or returns `None` if it is not implemented.
pub(crate) fn call_on_character(unit: u16, name: &str, args: &[Value]) -> Option<Value> {
    let c = u8::try_from(unit).ok().filter(u8::is_ascii)?;
    if !args.is_empty() {
        return None;
    }
    Some(match name {
        "isDigit" => Value::Boolean(c.is_ascii_digit()),
        "isLetter" => Value::Boolean(c.is_ascii_alphabetic()),
        "isLetterOrDigit" => Value::Boolean(c.is_ascii_alphanumeric()),
        "isUpperCase" => Value::Boolean(c.is_ascii_uppercase()),
        "isLowerCase" => Value::Boolean(c.is_ascii_lowercase()),
        "toUpperCase" => Value::Character(c.to_ascii_uppercase().into()),
        "toLowerCase" => Value::Character(c.to_ascii_lowercase().into()),
        _ => return None,
    })
}

/// Methods that work with several strings, closures or patterns.
fn more(
    host: &mut dyn Host,
    receiver: Value,
    text: &Text,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    if let Some(value) = call_on_text(host, text, name, args)? {
        return Ok(Some(if name == "eachMatch" { receiver } else { value }));
    }
    let length = text.len();
    Ok(Some(match (name, args) {
        ("getAt", [at]) => return index::of_text(host, text, *at),
        ("split", []) => {
            let parts = tokens(text, &Text::from(" \t\n\r\u{c}"));
            string_array(host, parts)
        }
        ("tokenize", []) => {
            let parts = tokens(text, &Text::from(" \t\n\r\u{c}"));
            string_list(host, parts)
        }
        ("tokenize", [delimiters])
            if delimiters.is_text(host.heap()) || matches!(delimiters, Value::Character(_)) =>
        {
            let delimiters = to_text(host, *delimiters)?;
            string_list(host, tokens(text, &delimiters))
        }
        ("readLines", []) => string_list(host, lines(text)),
        ("collectReplacements", [closure]) if is_closure(host, *closure) => {
            let params = match host.object(*closure) {
                Some(Object::Closure(closure)) => match closure.kind {
                    ClosureKind::Code { index, .. } => host.closure_params(index),
                    _ => return host.unsupported("collectReplacements() with this closure"),
                },
                _ => Vec::new(),
            };
            let takes_char = matches!(params[..], [Class::Character | Class::PrimitiveChar]);
            let mut result = TextBuilder::new();
            for unit in text.units() {
                let argument = if takes_char {
                    Value::Character(unit)
                } else {
                    host.string(Text::from_units([unit]))
                };
                let unit = Text::from_units([unit]);
                host.keep(argument);
                match host.call(*closure, &[argument])? {
                    Value::Null => result.push_text(&unit),
                    new if new.is(host.heap(), Class::String) => {
                        result.push_text(&to_text(host, new)?);
                    }
                    _ => return host.unsupported("replacements that are no strings"),
                }
            }
            host.string(result.finish())
        }
        ("eachLine", [closure]) if is_closure(host, *closure) => {
            each_line(host, text, 0, *closure)?
        }
        ("eachLine", [Value::Integer(first), closure]) if is_closure(host, *closure) => {
            each_line(host, text, *first, *closure)?
        }
        ("takeWhile" | "dropWhile", [closure]) if is_closure(host, *closure) => {
            let mut at = 0;
            while at < length {
                let item = host.string(text.slice(at, at + 1));
                let result = host.call(*closure, &[item])?;
                if !is_true(host, result)? {
                    break;
                }
                at += 1;
            }
            host.string(match name {
                "takeWhile" => text.slice(0, at),
                _ => text.slice(at, length),
            })
        }
        ("takeRight" | "dropRight", [Value::Integer(n)]) => {
            let at = length - usize::try_from(*n).unwrap_or(0).min(length);
            host.string(match name {
                "takeRight" => text.slice(at, length),
                _ => text.slice(0, at),
            })
        }
        ("takeAfter" | "takeBefore", [mark]) if mark.is_text(host.heap()) => {
            let mark = to_text(host, *mark)?;
            let at = if mark.is_empty() || length <= mark.len() {
                None
            } else {
                text.find(&mark, 0)
            };
            let part = at.map_or_else(
                || Text::from(""),
                |at| match name {
                    "takeAfter" => text.slice(at + mark.len(), length),
                    _ => text.slice(0, at),
                },
            );
            host.string(part)
        }
        ("isBlank" | "isAllWhitespace", []) => Value::Boolean(text.units().all(is_space)),
        ("strip", []) => {
            let units: Vec<u16> = text.units().collect();
            let start = units.iter().position(|unit| !is_space(*unit));
            let start = start.unwrap_or(length);
            let end = units.iter().rposition(|unit| !is_space(*unit));
            host.string(text.slice(start, end.map_or(start, |at| at + 1)))
        }
        ("toBoolean", []) => {
            let word = text.to_output();
            let word = word.trim_matches(|c| c <= ' ').to_ascii_lowercase();
            Value::Boolean(matches!(word.as_str(), "y" | "true" | "1"))
        }
        // The methods of Java's `String` hide the ones that Groovy adds.
        ("stripIndent", []) if receiver.as_string(host.heap()).is_some() => {
            let text = strip_common_indent(text);
            host.string(text)
        }
        ("stripIndent", []) => {
            let mut spaces: Option<usize> = None;
            for line in lines(text) {
                if line.units().all(is_space) {
                    continue;
                }
                let most = spaces.unwrap_or(line.len());
                spaces = Some(line.units().take(most).take_while(|u| is_space(*u)).count());
            }
            let text = strip_indent(text, spaces.unwrap_or(0));
            host.string(text)
        }
        ("stripIndent", [Value::Integer(n)]) => {
            let text = strip_indent(text, usize::try_from(*n).unwrap_or(0));
            host.string(text)
        }
        ("join", []) => return host.unsupported("String.join without arguments"),
        ("join", [separator]) if separator.is_text(host.heap()) => host.string(""),
        ("multiply", [times]) if times.is(host.heap(), Class::Number) => {
            binary(host, Operator::Multiply, receiver, *times)?
        }
        ("stripMargin", []) => {
            let text = strip_margin(text, 0x7c);
            host.string(text)
        }
        ("stripMargin", [mark])
            if mark.is_text(host.heap()) || matches!(mark, Value::Character(_)) =>
        {
            let mark = to_text(host, *mark)?;
            let text = strip_margin(text, mark.units().next().unwrap_or(0x7c));
            host.string(text)
        }
        _ => return Ok(None),
    }))
}

fn string_list(host: &mut dyn Host, parts: Vec<Text>) -> Value {
    let items = parts.into_iter().map(|part| host.string(part)).collect();
    host.list(items)
}

/// What a `StringTokenizer` of Java finds.
fn tokens(text: &Text, delimiters: &Text) -> Vec<Text> {
    let delimiters: Vec<u16> = delimiters.units().collect();
    let mut tokens = Vec::new();
    let mut start = None;
    for (at, unit) in text.units().enumerate() {
        let is_delimiter = delimiters.contains(&unit);
        if let Some(from) = start
            && is_delimiter
        {
            tokens.push(text.slice(from, at));
            start = None;
        } else if start.is_none() && !is_delimiter {
            start = Some(at);
        }
    }
    if let Some(from) = start {
        tokens.push(text.slice(from, text.len()));
    }
    tokens
}

/// The lines as a `BufferedReader` of Java reads them.
fn lines(text: &Text) -> Vec<Text> {
    const FEED: u16 = 0x0a;
    const RETURN: u16 = 0x0d;
    let mut lines = Vec::new();
    let mut start = 0;
    let mut at = 0;
    while at < text.len() {
        let unit = text.unit(at);
        at += 1;
        if unit == FEED || unit == RETURN {
            lines.push(text.slice(start, at - 1));
            if unit == RETURN && at < text.len() && text.unit(at) == FEED {
                at += 1;
            }
            start = at;
        }
    }
    if start < text.len() {
        lines.push(text.slice(start, text.len()));
    }
    lines
}

fn each_line(host: &mut dyn Host, text: &Text, first: i32, closure: Value) -> Result<Value> {
    let numbered = max_params(host, closure) == 2;
    let mut result = Value::Null;
    for (at, line) in lines(text).into_iter().enumerate() {
        let line = host.string(line);
        let number = Value::Integer(first.wrapping_add(at as i32));
        let args = [line, number];
        result = host.call(closure, if numbered { &args } else { &args[..1] })?;
    }
    Ok(result)
}

/// Java's `Character.isWhitespace`.
fn is_space(unit: u16) -> bool {
    match unit {
        0x09..=0x0d | 0x1c..=0x20 => true,
        0x85 | 0xa0 | 0x2007 | 0x202f => false,
        _ => char::from_u32(unit.into()).is_some_and(char::is_whitespace),
    }
}

/// Joins changed lines, with a line break at the end only if there was one.
fn join_lines(text: &Text, change: impl Fn(Text) -> Text) -> Text {
    let mut out = TextBuilder::new();
    for (at, line) in lines(text).into_iter().enumerate() {
        if at > 0 {
            out.push_str("\n");
        }
        out.push_text(&change(line));
    }
    if text.units().next_back() == Some(0x0a) {
        out.push_str("\n");
    }
    out.finish()
}

fn strip_indent(text: &Text, count: usize) -> Text {
    if count == 0 {
        return text.clone();
    }
    join_lines(text, |line| {
        if line.units().all(is_space) {
            return Text::from("");
        }
        line.slice(count.min(line.len()), line.len())
    })
}

/// `String.stripIndent()` of Java.
fn strip_common_indent(text: &Text) -> Text {
    let mut all = lines(text);
    let ends_with_break = matches!(text.units().next_back(), Some(0x0a | 0x0d));
    let indent = |line: &Text| line.units().take_while(|unit| is_space(*unit)).count();
    let last = all.len().wrapping_sub(1);
    let common = if ends_with_break {
        0
    } else {
        let lines = all.iter().enumerate();
        let counted = lines.filter(|(at, line)| *at == last || indent(line) < line.len());
        counted.map(|(_, line)| indent(line)).min().unwrap_or(0)
    };
    if ends_with_break {
        all.push(Text::from(""));
    }
    let mut out = TextBuilder::new();
    for (at, line) in all.iter().enumerate() {
        if at > 0 {
            out.push_str("\n");
        }
        let trailing = line.units().rev().take_while(|unit| is_space(*unit));
        let end = line.len() - trailing.count();
        out.push_text(&line.slice(common.min(end), end));
    }
    out.finish()
}

fn strip_margin(text: &Text, mark: u16) -> Text {
    join_lines(text, |line| {
        let at = line.units().take_while(|unit| *unit <= 0x20).count();
        if at < line.len() && line.unit(at) == mark {
            line.slice(at + 1, line.len())
        } else {
            line
        }
    })
}

/// Calls a method on a `StringBuffer` or `StringBuilder`, or returns `None` if
/// it is not implemented.
pub(crate) fn call_on_buffer(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    // These do not copy the text, so that building a long one stays fast.
    match (name, args) {
        ("append" | "leftShift", [added]) => {
            let class = added.class(host.heap()).and_then(Class::element);
            let added = match class {
                Some(Class::PrimitiveChar) if name == "append" => to_text(host, *added)?,
                _ => to_java_text(host, *added)?,
            };
            host.heap_mut().grew(added.len());
            if let Some(Object::Buffer(buffer)) = host.heap_mut().object_mut(receiver) {
                buffer.text.push_text(&added);
            }
            return Ok(Some(receiver));
        }
        ("length" | "size" | "isEmpty", []) => {
            if let Some(Object::Buffer(buffer)) = host.object(receiver) {
                return Ok(Some(match name {
                    "isEmpty" => Value::Boolean(buffer.text.is_empty()),
                    _ => Value::Integer(buffer.text.len() as i32),
                }));
            }
        }
        ("charAt", [Value::Integer(at)]) => {
            if let Some(Object::Buffer(buffer)) = host.object(receiver)
                && let Some(unit) = usize::try_from(*at)
                    .ok()
                    .and_then(|at| buffer.text.unit(at))
            {
                return Ok(Some(Value::Character(unit)));
            }
        }
        _ => {}
    }
    let text = to_text(host, receiver)?;
    let length = text.len();
    let place = |n: i32| usize::try_from(n).ok().filter(|at| *at <= length);
    let outside = |host: &dyn Host| host.unsupported("this index of a string buffer");
    let changed = match (name, args) {
        ("toString", []) => return Ok(Some(host.string(text))),
        ("getAt", [at]) => return index::of_text(host, &text, *at),
        ("indexOf" | "lastIndexOf" | "substring" | "charAt", _)
            if args.iter().all(|arg| {
                arg.as_string(host.heap()).is_some() || matches!(arg, Value::Integer(_))
            }) =>
        {
            let text = host.string(text);
            host.keep(text);
            return call(host, text, name, args);
        }
        ("reverse", []) => reversed(&text)?,
        ("insert", [Value::Integer(at), added]) => {
            let Some(at) = place(*at) else {
                return outside(host);
            };
            let added = to_java_text(host, *added)?;
            spliced(&text, at, at, &added)
        }
        ("delete", [Value::Integer(from), Value::Integer(to)]) => {
            match (place(*from), usize::try_from(*to)) {
                (Some(from), Ok(to)) if from <= to => {
                    spliced(&text, from, to.min(length), &Text::from(""))
                }
                _ => return outside(host),
            }
        }
        ("replace", [Value::Integer(from), Value::Integer(to), with])
            if with.is_text(host.heap()) =>
        {
            let with = to_text(host, *with)?;
            match (place(*from), usize::try_from(*to)) {
                (Some(from), Ok(to)) if from <= to => spliced(&text, from, to.min(length), &with),
                _ => return outside(host),
            }
        }
        ("deleteCharAt", [Value::Integer(at)]) => match place(*at) {
            Some(at) if at < length => spliced(&text, at, at + 1, &Text::from("")),
            _ => return outside(host),
        },
        ("setCharAt", [Value::Integer(at), Value::Character(unit)]) => match place(*at) {
            Some(at) if at < length => spliced(&text, at, at + 1, &Text::from_units([*unit])),
            _ => return outside(host),
        },
        ("setLength", [Value::Integer(n)]) => match place(*n) {
            Some(n) => text.slice(0, n),
            None => return outside(host),
        },
        _ => return Ok(None),
    };
    if let Some(Object::Buffer(buffer)) = host.heap_mut().object_mut(receiver) {
        buffer.text = TextBuilder::new();
        buffer.text.push_text(&changed);
    }
    Ok(Some(match name {
        "setLength" | "setCharAt" => Value::Null,
        _ => receiver,
    }))
}

/// The text with the part between two places replaced.
fn spliced(text: &Text, from: usize, to: usize, with: &Text) -> Text {
    let mut out = TextBuilder::new();
    out.push_text(&text.slice(0, from));
    out.push_text(with);
    out.push_text(&text.slice(to, text.len()));
    out.finish()
}
