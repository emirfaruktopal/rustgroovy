//! `groovy.json`: `JsonSlurper`, `JsonOutput` and `JsonBuilder`. The parser,
//! the writer and `prettyPrint` follow the code of Groovy 6.0.1 step by step,
//! because their results for malformed text depend on its details. Where that
//! code fails in ways that are not ported, the script stops as unsupported.

use std::str::FromStr;

use num_bigint::BigInt;
use rustgroovy_runtime::{
    BigDecimal, Class, Fault, Host, Json, List, Object, Result, Table, Text, Value,
    double_to_string, entry_value, float_to_string, has_method, items_of, map_put, to_java_text,
    to_text,
};

use crate::callback::is_closure;
use crate::closure::call_delegated;

const EXCEPTION: &str = "groovy.json.JsonException";
const MAX_DEPTH: usize = 1000;
const MAX_NUMBER_LENGTH: usize = 1000;

fn json_error(message: impl Into<String>) -> Box<Fault> {
    Fault::exception(EXCEPTION, message)
}

fn too_deep() -> Box<Fault> {
    json_error(format!(
        "Maximum JSON nesting depth of {MAX_DEPTH} exceeded"
    ))
}

fn units(text: &str) -> impl Iterator<Item = u16> + '_ {
    text.encode_utf16()
}

/// `new JsonSlurper()` and `new JsonBuilder(...)`.
pub fn new_json(host: &mut dyn Host, class: Class, args: &[Value]) -> Result<Option<Value>> {
    let json = match (class, args) {
        (Class::JsonSlurper, []) => Json::Slurper,
        (Class::JsonBuilder, []) => Json::Builder(Value::Null),
        (Class::JsonBuilder, [content]) if *content != Value::Null => Json::Builder(*content),
        _ => return Ok(None),
    };
    Ok(Some(host.heap_mut().allocate(Object::Json(json))))
}

/// Methods of the objects of `groovy.json`.
pub(crate) fn call(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let Some(Object::Json(json)) = host.object(receiver) else {
        return Ok(None);
    };
    let json = *json;
    if matches!(name, "equals" | "hashCode" | "getClass" | "is")
        || matches!(name, "with" | "tap") && has_method(host.heap(), receiver, name, args)
    {
        return Ok(None);
    }
    let class = receiver.class(host.heap()).map_or("", Class::simple_name);
    let unsupported = || Fault::unsupported(format!("the method {class}.{name}()"));
    match json {
        Json::Slurper => match (name, args) {
            ("parseText", [Value::Null]) => {
                Err(Fault::illegal_argument("Text must not be null or empty"))
            }
            ("parseText", [text]) if text.is_text(host.heap()) => {
                let text = to_text(host, *text)?;
                if text.is_empty() {
                    return Err(Fault::illegal_argument("Text must not be null or empty"));
                }
                let chars: Vec<u16> = text.units().collect();
                parse(host, &chars).map(Some)
            }
            ("parse", [file]) if matches!(host.object(*file), Some(Object::File(_))) => {
                parse_file(host, *file).map(Some)
            }
            _ if has_method(host.heap(), receiver, name, args) => Err(unsupported()),
            _ => Ok(None),
        },
        Json::Builder(content) => match (name, args) {
            ("toString", []) => {
                let text = to_json(host, content)?;
                Ok(Some(host.string(text)))
            }
            ("toPrettyString", []) => {
                let text = to_json(host, content)?;
                let text = pretty_print(&text.units().collect::<Vec<_>>())?;
                Ok(Some(host.string(text)))
            }
            ("getContent", []) => Ok(Some(content)),
            ("call", _) => call_builder(host, receiver, args).map(Some),
            _ if has_method(host.heap(), receiver, name, args) => Err(unsupported()),
            _ => build(host, receiver, name, args).map(Some),
        },
        Json::Delegate(_) if has_method(host.heap(), receiver, name, args) => Err(unsupported()),
        Json::Delegate(map) => add_to_delegate(host, map, name, args).map(Some),
    }
}

/// `JsonOutput.name(args)`
pub(crate) fn call_output(
    host: &mut dyn Host,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    match (name, args) {
        ("toJson", [value]) => {
            let text = to_json(host, *value)?;
            Ok(Some(host.string(text)))
        }
        ("prettyPrint", [text]) if text.is_text(host.heap()) => {
            let text = to_text(host, *text)?;
            let text = pretty_print(&text.units().collect::<Vec<_>>())?;
            Ok(Some(host.string(text)))
        }
        _ => Ok(None),
    }
}

fn parse_file(host: &mut dyn Host, file: Value) -> Result<Value> {
    let Some(Object::File(path)) = host.object(file) else {
        unreachable!("the caller checked for a file")
    };
    let path = path.clone();
    let bytes =
        std::fs::read(&*path).map_err(|_| json_error(format!("Unable to process file: {path}")))?;
    // Larger files go to another parser of Groovy.
    if bytes.is_empty() || bytes.len() >= 2_000_000 {
        return host.unsupported("parsing an empty or large JSON file");
    }
    let Ok(text) = String::from_utf8(bytes) else {
        return host.unsupported("JSON files that are not UTF-8");
    };
    let chars: Vec<u16> = units(&text).collect();
    parse(host, &chars)
}

/// Why parsing stopped.
enum Stop {
    /// A `JsonException` with this message.
    Json(String),
    /// Java's `ArrayIndexOutOfBoundsException` at this index.
    Bounds(isize),
    Fault(Box<Fault>),
}

type Parsed<T> = std::result::Result<T, Stop>;

impl From<Box<Fault>> for Stop {
    fn from(fault: Box<Fault>) -> Self {
        Self::Fault(fault)
    }
}

fn not_ported(what: &str) -> Stop {
    Stop::Fault(Fault::unsupported(format!("JSON text with {what}")))
}

/// What Groovy shows of a character in its messages, or `None` for half of a
/// surrogate pair, which Java would print as `?`.
fn describe(c: u16) -> Option<String> {
    let shown = match c {
        32 => "[SPACE]".to_owned(),
        9 => "[TAB]".to_owned(),
        10 => "[NEWLINE]".to_owned(),
        _ => format!("'{}'", char::from_u32(c.into())?),
    };
    Some(format!("{shown} with an int value of {c}"))
}

fn is(c: u16, ascii: char) -> bool {
    u32::from(c) == u32::from(ascii)
}

/// `JsonParserCharArray`
struct Parser<'a> {
    host: &'a mut dyn Host,
    chars: &'a [u16],
    index: isize,
    current: u16,
    open_braces: i32,
    depth: usize,
}

/// Parses text that is not empty.
fn parse(host: &mut dyn Host, chars: &[u16]) -> Result<Value> {
    let mut parser = Parser {
        host,
        chars,
        index: 0,
        current: 0,
        open_braces: 0,
        depth: 0,
    };
    let result = parser.value().and_then(|value| match parser.open_braces {
        0 => Ok(value),
        _ => Err(parser.complain("Curly braces do not match")),
    });
    result.map_err(|stop| match stop {
        Stop::Json(message) => json_error(message),
        Stop::Bounds(index) => Fault::exception(
            "java.lang.ArrayIndexOutOfBoundsException",
            format!("Index {index} out of bounds for length {}", chars.len()),
        ),
        Stop::Fault(fault) => fault,
    })
}

impl Parser<'_> {
    fn len(&self) -> isize {
        self.chars.len() as isize
    }

    fn at(&self, index: isize) -> Parsed<u16> {
        let found = usize::try_from(index)
            .ok()
            .and_then(|at| self.chars.get(at));
        found.copied().ok_or(Stop::Bounds(index))
    }

    fn has_more(&self) -> bool {
        self.index < self.len() - 1
    }

    fn has_current(&self) -> bool {
        self.index < self.len()
    }

    /// `CharScanner.errorDetails`
    fn complain(&self, message: &str) -> Stop {
        let chars = self.chars;
        let index = usize::try_from(self.index).unwrap_or_default();
        let before = &chars[..index.min(chars.len())];
        let line = before.iter().filter(|c| is(**c, '\n')).count();
        let start = before
            .iter()
            .rposition(|c| is(*c, '\n'))
            .map_or(0, |at| at + 1);
        let count = chars[start..].iter().take_while(|c| !is(**c, '\n')).count();
        let (Ok(text), Some(current)) = (
            String::from_utf16(&chars[start..start + count]),
            describe(self.current),
        ) else {
            return not_ported("an error next to half of a surrogate pair");
        };
        let dots = ".".repeat(index - start);
        Stop::Json(format!(
            "{message}\n\nThe current character read is {current}\n{message}\nline number {}\n\
             index number {index}\n{text}\n{dots}^",
            line + 1
        ))
    }

    fn enter(&mut self) -> Parsed<()> {
        self.depth += 1;
        match self.depth > MAX_DEPTH {
            true => Err(Stop::Fault(too_deep())),
            false => Ok(()),
        }
    }

    fn skip_white_space(&mut self) -> Parsed<()> {
        if self.has_current() {
            self.current = self.at(self.index)?;
        }
        if self.current <= 32 {
            let mut index = self.index;
            while index < self.len() && self.at(index)? <= 32 {
                index += 1;
            }
            // Java's loop ends one past the text, and the last index is used.
            if index >= self.len() {
                index -= 1;
            }
            self.current = self.at(index)?;
            self.index = index;
        }
        Ok(())
    }

    fn value(&mut self) -> Parsed<Value> {
        self.skip_white_space()?;
        let c = self.current;
        match char::from_u32(c.into()).unwrap_or_default() {
            '"' => {
                let text = self.string()?;
                Ok(self.host.string(text))
            }
            't' => self.constant("true", Value::Boolean(true), "true not parsed properly"),
            'f' => self.constant("false", Value::Boolean(false), "false not parsed properly"),
            'n' => self.constant("null", Value::Null, "null not parse properly"),
            '[' => self.array(),
            '{' => self.object(),
            '0'..='9' | '-' => self.number(),
            _ => Err(self.complain(
                "Unable to determine the current character, it is not a string, number, array, \
                 or object",
            )),
        }
    }

    fn constant(&mut self, word: &str, value: Value, message: &str) -> Parsed<Value> {
        let word: Vec<u16> = units(word).collect();
        if self.index + word.len() as isize <= self.len() {
            // Java moves the index before each comparison but the first.
            let mut matched = true;
            for (at, expected) in word.iter().enumerate() {
                if at > 0 {
                    self.index += 1;
                }
                if self.at(self.index)? != *expected {
                    matched = false;
                    break;
                }
            }
            if matched {
                self.index += 1;
                return Ok(value);
            }
        }
        Err(self.complain(message))
    }

    /// `CharScanner.parseJsonNumber`
    fn number(&mut self) -> Parsed<Value> {
        let from = self.index;
        let mut index = from;
        if is(self.at(index)?, '-') {
            index += 1;
        }
        if index >= self.len() {
            return Err(not_ported("a lone minus sign"));
        }
        let (mut dot, mut simple) = (false, true);
        while index < self.len() {
            let c = self.at(index)?;
            match char::from_u32(c.into()).unwrap_or_default() {
                '0'..='9' => {}
                _ if c <= 32 => break,
                ',' | '}' | ']' => break,
                '.' if !dot => dot = true,
                'E' | 'e' | '-' | '+' => simple = false,
                _ => return Err(not_ported("an unexpected character in a number")),
            }
            index += 1;
        }
        let length = (index - from) as usize;
        if length > MAX_NUMBER_LENGTH {
            return Err(Stop::Json(format!(
                "JSON number length of {length} exceeds the maximum of {MAX_NUMBER_LENGTH}"
            )));
        }
        let digits = &self.chars[from as usize..index as usize];
        let text = String::from_utf16_lossy(digits);
        let value = if !dot && simple {
            if digits.iter().all(|c| is(*c, '-')) {
                return Err(not_ported("a lone minus sign"));
            }
            if fits(digits, "2147483647", "-2147483648") {
                Value::Integer(parse_long(digits) as i32)
            } else if fits(digits, "9223372036854775807", "-9223372036854775808") {
                Value::Long(parse_long(digits))
            } else {
                let n = BigInt::from_str(&text).map_err(|_| not_ported("this number"))?;
                self.host.heap_mut().big_integer(n)
            }
        } else {
            let n = BigDecimal::parse(&text).ok_or_else(|| not_ported("this number"))?;
            self.host.heap_mut().big_decimal(n)
        };
        self.index = index;
        Ok(value)
    }

    fn string(&mut self) -> Parsed<Text> {
        let chars = self.chars;
        let mut index = self.index;
        if is(self.at(index)?, '"') {
            index += 1;
        }
        let start = index as usize;
        let mut at = start;
        while at < chars.len() && !is(chars[at], '"') && !is(chars[at], '\\') {
            at += 1;
        }
        let text = if at < chars.len() && is(chars[at], '\\') {
            let mut escape = false;
            while at < chars.len() && !(is(chars[at], '"') && !escape) {
                escape = is(chars[at], '\\') && !escape;
                at += 1;
            }
            let decoded = decode_escapes(&chars[start..at]);
            decoded.ok_or_else(|| Stop::Json("Unable to decode string".to_owned()))?
        } else {
            Text::from_units(chars[start..at].iter().copied())
        };
        self.index = (at + usize::from(at < chars.len())) as isize;
        Ok(text)
    }

    fn object(&mut self) -> Parsed<Value> {
        self.enter()?;
        let result = self.entries();
        self.depth -= 1;
        result
    }

    fn entries(&mut self) -> Parsed<Value> {
        if is(self.current, '{') {
            if self.has_current() {
                self.open_braces += 1;
            }
            self.index += 1;
        }
        let map = self.host.heap_mut().map(Class::LazyMap, Table::default());
        while self.index < self.len() {
            self.skip_white_space()?;
            if is(self.current, '"') {
                let key = self.string()?;
                self.skip_white_space()?;
                if !is(self.current, ':') {
                    let current = describe(self.current)
                        .ok_or_else(|| not_ported("half of a surrogate pair"))?;
                    return Err(
                        self.complain(&format!("expecting current character to be {current}\n"))
                    );
                }
                self.index += 1;
                self.skip_white_space()?;
                let value = self.value()?;
                self.skip_white_space()?;
                let key = self.host.string(key);
                map_put(self.host, map, key, value)?;
            }
            if is(self.current, '}') {
                if self.has_current() {
                    self.open_braces -= 1;
                }
                self.index += 1;
                break;
            } else if is(self.current, ',') {
                self.index += 1;
            } else {
                let current =
                    describe(self.current).ok_or_else(|| not_ported("half of a surrogate pair"))?;
                return Err(self.complain(&format!(
                    "expecting '}}' or ',' but got current char {current}"
                )));
            }
        }
        Ok(map)
    }

    fn array(&mut self) -> Parsed<Value> {
        self.enter()?;
        let result = self.items();
        self.depth -= 1;
        let (items, found_end) = match result {
            Ok(found) => found,
            Err(Stop::Bounds(_)) => return Err(self.complain("issue parsing JSON array")),
            Err(stop) => return Err(stop),
        };
        if !found_end {
            return Err(self.complain("Did not find end of Json Array"));
        }
        Ok(self.host.list(items))
    }

    fn items(&mut self) -> Parsed<(Vec<Value>, bool)> {
        if is(self.current, '[') {
            self.index += 1;
        }
        self.skip_white_space()?;
        if is(self.current, ']') {
            self.index += 1;
            return Ok((Vec::new(), true));
        }
        let mut items = Vec::new();
        while self.has_more() {
            items.push(self.value()?);
            let c = self.at(self.index)?;
            if is(c, ',') {
                self.index += 1;
                continue;
            } else if is(c, ']') {
                self.index += 1;
                return Ok((items, true));
            }
            let last = self.index;
            self.skip_white_space()?;
            let c = self.at(self.index)?;
            if is(c, ',') {
                self.index += 1;
            } else if is(c, ']') && last != self.index {
                self.index += 1;
                return Ok((items, true));
            } else {
                let shown = describe(c).ok_or_else(|| not_ported("half of a surrogate pair"))?;
                return Err(self.complain(&format!(
                    "expecting a ',' or a ']',  but got \nthe current character of  {shown}  on \
                     array index of {} \n",
                    items.len()
                )));
            }
        }
        Ok((items, false))
    }
}

/// Whether digits with an optional minus fit, compared as Groovy compares them.
fn fits(digits: &[u16], max: &str, min: &str) -> bool {
    let limit: Vec<u16> = units(if is(digits[0], '-') { min } else { max }).collect();
    match digits.len().cmp(&limit.len()) {
        std::cmp::Ordering::Less => true,
        std::cmp::Ordering::Greater => false,
        std::cmp::Ordering::Equal => digits <= &limit[..],
    }
}

/// Digits that fit, with Java's overflow for the smallest value.
fn parse_long(digits: &[u16]) -> i64 {
    let negative = is(digits[0], '-');
    let digits = &digits[usize::from(negative)..];
    let n = digits.iter().fold(0i64, |n, digit| {
        n.wrapping_mul(10)
            .wrapping_add(i64::from(*digit) - i64::from(b'0'))
    });
    if negative { n.wrapping_neg() } else { n }
}

/// `CharBuf.decodeJsonString`
fn decode_escapes(chars: &[u16]) -> Option<Text> {
    let mut out = Vec::with_capacity(chars.len());
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        if !is(c, '\\') {
            out.push(c);
            index += 1;
            continue;
        }
        let escaped = *chars.get(index + 1)?;
        index += 1;
        let decoded = match char::from_u32(escaped.into()).unwrap_or_default() {
            'n' => '\n' as u16,
            '/' => '/' as u16,
            '"' => '"' as u16,
            'f' => 0x0c,
            't' => '\t' as u16,
            '\\' => '\\' as u16,
            'b' => 0x08,
            'r' => '\r' as u16,
            'u' if index + 4 < chars.len() => {
                let hex = String::from_utf16(&chars[index + 1..index + 5]).ok()?;
                if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
                    return None;
                }
                index += 4;
                u16::from_str_radix(&hex, 16).ok()?
            }
            _ => return None,
        };
        out.push(decoded);
        index += 1;
    }
    Some(Text::from_units(out))
}

/// `DefaultJsonGenerator.toJson`
fn to_json(host: &mut dyn Host, value: Value) -> Result<Text> {
    let kept = host.kept();
    let mut out = Vec::new();
    let result = write(host, value, &mut out);
    host.release(kept);
    result.map(|()| Text::from_units(out))
}

/// The items or entries to write, kept because a closure among them can
/// collect garbage.
fn kept_items(host: &mut dyn Host, value: Value) -> Result<Vec<Value>> {
    let items = items_of(host, value)?;
    for item in &items {
        host.keep(*item);
    }
    Ok(items)
}

fn push(out: &mut Vec<u16>, text: &str) {
    out.extend(units(text));
}

/// `CharBuf.addJsonEscapedString` for text that is not empty.
fn push_escaped(out: &mut Vec<u16>, text: impl IntoIterator<Item = u16>) {
    out.push('"' as u16);
    for c in text {
        match c {
            0x22 => push(out, "\\\""),
            0x5c => push(out, "\\\\"),
            0x08 => push(out, "\\b"),
            0x0c => push(out, "\\f"),
            0x0a => push(out, "\\n"),
            0x0d => push(out, "\\r"),
            0x09 => push(out, "\\t"),
            _ if !(32..=126).contains(&c) => push(out, &format!("\\u{c:04x}")),
            _ => out.push(c),
        }
    }
    out.push('"' as u16);
}

fn push_text(out: &mut Vec<u16>, text: &Text) {
    match text.is_empty() {
        true => push(out, "\"\""),
        false => push_escaped(out, text.units()),
    }
}

fn check_number(text: String, finite: bool, nan: bool) -> Result<String> {
    let problem = match (finite, nan) {
        (_, true) => "NaN are not allowed in JSON.",
        (false, _) => "infinite are not allowed in JSON.",
        _ => return Ok(text),
    };
    Err(json_error(format!(
        "Number {text} can't be serialized as JSON: {problem}"
    )))
}

fn write(host: &mut dyn Host, value: Value, out: &mut Vec<u16>) -> Result<()> {
    host.check_stack()?;
    let text = match value {
        Value::Null => "null".to_owned(),
        Value::Boolean(b) => b.to_string(),
        Value::Byte(n) => n.to_string(),
        Value::Short(n) => n.to_string(),
        Value::Integer(n) => n.to_string(),
        Value::Long(n) => n.to_string(),
        Value::Float(n) => check_number(float_to_string(n), n.is_finite(), n.is_nan())?,
        Value::Double(n) => check_number(double_to_string(n), n.is_finite(), n.is_nan())?,
        Value::Character(c) => {
            push_escaped(out, [c]);
            return Ok(());
        }
        Value::Class(_) | Value::Script => return host.unsupported("this value in JSON"),
        Value::Object(_) => return write_object(host, value, out),
    };
    push(out, &text);
    Ok(())
}

fn write_object(host: &mut dyn Host, value: Value, out: &mut Vec<u16>) -> Result<()> {
    let class = value.class(host.heap()).unwrap_or(Class::Object);
    match host.object(value) {
        Some(Object::String(_) | Object::GString(_) | Object::Buffer(_)) => {
            let text = to_text(host, value)?;
            push_text(out, &text);
        }
        Some(Object::BigInteger(_) | Object::BigDecimal(_)) => {
            let text = to_java_text(host, value)?;
            out.extend(text.units());
        }
        Some(Object::Map(_) | Object::MapWithDefault { .. }) => write_map(host, value, out)?,
        Some(Object::Entry(entry)) => {
            let (key, entry_value) = (entry.key, entry_value(host.heap(), value));
            push(out, "{\"key\":");
            write(host, key, out)?;
            push(out, ",\"value\":");
            write(host, entry_value, out)?;
            push(out, "}");
        }
        Some(Object::Closure(_)) if class == Class::Closure => {
            let content = delegate_content(host, value, None)?;
            write_map(host, content, out)?;
        }
        Some(Object::Instance(_)) if host.heap().java_collection(value).is_some() => {
            let copy = host.copy_java(value)?;
            write(host, copy, out)?;
        }
        Some(Object::Instance(_) | Object::Time(_)) if class.is_enum() => {
            let name = host.invoke(value, "name", &[])?;
            let name = to_text(host, name)?;
            out.push('"' as u16);
            out.extend(name.units());
            out.push('"' as u16);
        }
        Some(
            Object::List(_)
            | Object::SubList(_)
            | Object::Set(_)
            | Object::Array(_)
            | Object::Range(_)
            | Object::View(_)
            | Object::Iterator(_),
        ) => {
            let items = kept_items(host, value)?;
            if items.is_empty() {
                push(out, "[]");
                return Ok(());
            }
            out.push('[' as u16);
            for item in items {
                write(host, item, out)?;
                out.push(',' as u16);
            }
            out.pop();
            out.push(']' as u16);
        }
        _ => {
            let class = class.name();
            return host.unsupported(&format!("writing objects of {class} as JSON"));
        }
    }
    Ok(())
}

fn write_map(host: &mut dyn Host, map: Value, out: &mut Vec<u16>) -> Result<()> {
    let entries = kept_items(host, map)?;
    if entries.is_empty() {
        push(out, "{}");
        return Ok(());
    }
    out.push('{' as u16);
    for entry in entries {
        let Some(Object::Entry(parts)) = host.object(entry) else {
            return host.unsupported("this map in JSON");
        };
        let key = parts.key;
        let value = entry_value(host.heap(), entry);
        if key == Value::Null {
            return Err(Fault::illegal_argument(
                "Maps with null keys can't be converted to JSON",
            ));
        }
        let name = to_java_text(host, key)?;
        push_text(out, &name);
        out.push(':' as u16);
        write(host, value, out)?;
        out.push(',' as u16);
    }
    out.pop();
    out.push('}' as u16);
    Ok(())
}

/// `JsonOutput.prettyPrint`, with the tokens of `JsonLexer`.
fn pretty_print(chars: &[u16]) -> Result<Text> {
    let lexing = || Fault::unsupported("JSON text that `prettyPrint` cannot read");
    let mut out = Vec::new();
    let (mut indent, mut depth, mut at) = (0isize, 0usize, 0usize);
    let push_indent = |out: &mut Vec<u16>, indent: isize| -> Result<()> {
        let count = usize::try_from(indent).map_err(|_| lexing())?;
        out.extend(std::iter::repeat_n(' ' as u16, count));
        Ok(())
    };
    loop {
        // `Character.isWhitespace` for ASCII; other characters fail as tokens.
        while at < chars.len() && matches!(chars[at], 9..=13 | 28..=32) {
            at += 1;
        }
        let Some(&c) = chars.get(at) else {
            break;
        };
        match char::from_u32(c.into()).unwrap_or_default() {
            open @ ('{' | '[') => {
                depth += 1;
                if depth > MAX_DEPTH {
                    return Err(too_deep());
                }
                indent += 4;
                out.extend([open as u16, '\n' as u16]);
                push_indent(&mut out, indent)?;
                at += 1;
            }
            close @ ('}' | ']') => {
                depth = depth.saturating_sub(1);
                indent -= 4;
                out.push('\n' as u16);
                if indent > 0 {
                    push_indent(&mut out, indent)?;
                }
                out.push(close as u16);
                at += 1;
            }
            ',' => {
                push(&mut out, ",\n");
                push_indent(&mut out, indent)?;
                at += 1;
            }
            ':' => {
                push(&mut out, ": ");
                at += 1;
            }
            '"' => {
                let Some((text, end)) = lex_string(chars, at).map_err(|()| lexing())? else {
                    break;
                };
                push_text(&mut out, &Text::from_units(text));
                at = end;
            }
            first @ ('t' | 'f' | 'n') => {
                let word = match first {
                    't' => "true",
                    'f' => "false",
                    _ => "null",
                };
                let word: Vec<u16> = units(word).collect();
                if chars.get(at..at + word.len()) != Some(&word[..]) {
                    return Err(lexing());
                }
                out.extend(&word);
                at += word.len();
            }
            '-' | '0'..='9' => {
                let length = chars[at..]
                    .iter()
                    .take_while(|c| matches!(**c, 0x30..=0x39 | 0x2b | 0x2d | 0x2e | 0x45 | 0x65))
                    .count();
                let number = &chars[at..at + length];
                if !is_json_number(number) {
                    return Err(lexing());
                }
                out.extend(number);
                at += length;
            }
            _ => return Err(lexing()),
        }
    }
    Ok(Text::from_units(out))
}

/// The text of a string token without its quotes and escapes, and where it
/// ends, or `None` if the text ends first.
fn lex_string(chars: &[u16], start: usize) -> std::result::Result<Option<(Vec<u16>, usize)>, ()> {
    let mut text = Vec::new();
    let mut at = start + 1;
    loop {
        let Some(&c) = chars.get(at) else {
            return Ok(None);
        };
        at += 1;
        if is(c, '"') {
            return Ok(Some((text, at)));
        }
        if !is(c, '\\') {
            text.push(c);
            continue;
        }
        let Some(&escaped) = chars.get(at) else {
            return Ok(None);
        };
        at += 1;
        let decoded = match char::from_u32(escaped.into()).unwrap_or_default() {
            '"' => '"' as u16,
            '\\' => '\\' as u16,
            '/' => '/' as u16,
            'b' => 0x08,
            'f' => 0x0c,
            'n' => '\n' as u16,
            'r' => '\r' as u16,
            't' => '\t' as u16,
            'u' => {
                let Some(hex) = chars.get(at..at + 4) else {
                    return Ok(None);
                };
                let hex = String::from_utf16(hex).map_err(|_| ())?;
                if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
                    return Err(());
                }
                at += 4;
                u16::from_str_radix(&hex, 16).map_err(|_| ())?
            }
            _ => return Err(()),
        };
        text.push(decoded);
    }
}

/// Whether a token is a number of JSON. Groovy may accept more, which then
/// stops the script as unsupported.
fn is_json_number(chars: &[u16]) -> bool {
    let text = String::from_utf16_lossy(chars);
    let rest = text.strip_prefix('-').unwrap_or(&text);
    let (mantissa, exponent) = match rest.find(['e', 'E']) {
        Some(at) => (&rest[..at], Some(&rest[at + 1..])),
        None => (rest, None),
    };
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (mantissa, None),
    };
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let exponent = exponent.map(|e| e.strip_prefix(['+', '-']).unwrap_or(e));
    digits(whole)
        && (whole == "0" || !whole.starts_with('0'))
        && fraction.is_none_or(digits)
        && exponent.is_none_or(digits)
}

/// `JsonDelegate.cloneDelegateAndGetContent`, or with an item,
/// `curryDelegateAndGetContent`. The map is kept.
fn delegate_content(host: &mut dyn Host, closure: Value, item: Option<Value>) -> Result<Value> {
    let max_params = value_max_params(host, closure);
    if max_params > 1 || (item.is_some() && max_params == 0) {
        return host.unsupported("closures with this many parameters in a JSON builder");
    }
    let map = host.heap_mut().map(Class::LinkedHashMap, Table::default());
    host.keep(map);
    let delegate = host.heap_mut().allocate(Object::Json(Json::Delegate(map)));
    host.keep(delegate);
    let args: Vec<Value> = item.into_iter().collect();
    call_delegated(host, closure, delegate, &args)?;
    Ok(map)
}

fn value_max_params(host: &dyn Host, closure: Value) -> usize {
    closure
        .as_closure(host.heap())
        .map_or(0, |closure| closure.max_params)
}

/// The content of each item for a closure. The list is kept.
fn each_content(host: &mut dyn Host, items: Value, closure: Value) -> Result<Value> {
    let mut contents = Vec::new();
    for item in items_of(host, items)? {
        contents.push(delegate_content(host, closure, Some(item))?);
    }
    let list = host.list(contents);
    host.keep(list);
    Ok(list)
}

fn set_content(host: &mut dyn Host, builder: Value, content: Value) -> Value {
    if let Some(Object::Json(json)) = host.heap_mut().object_mut(builder) {
        *json = Json::Builder(content);
    }
    content
}

/// `builder(args)`
fn call_builder(host: &mut dyn Host, builder: Value, args: &[Value]) -> Result<Value> {
    let heap = host.heap();
    let content = match args {
        [Value::Null] => return host.unsupported("`builder(null)`"),
        [closure] if is_closure(host, *closure) => delegate_content(host, *closure, None)?,
        [one] if one.is(heap, Class::Map) || one.is(heap, Class::List) => *one,
        [array] if matches!(heap.object(*array), Some(Object::Array(_))) => {
            let items = items_of(host, *array)?;
            host.list(items)
        }
        [items, closure] if items.is(heap, Class::Iterable) && is_closure(host, *closure) => {
            each_content(host, *items, *closure)?
        }
        _ => host.list(args.to_vec()),
    };
    Ok(set_content(host, builder, content))
}

/// `builder.name(args)`, which `JsonBuilder.invokeMethod` handles.
fn build(host: &mut dyn Host, builder: Value, name: &str, args: &[Value]) -> Result<Value> {
    let heap = host.heap();
    let value = match args {
        [] => host.heap_mut().map(Class::HashMap, Table::default()),
        [closure] if is_closure(host, *closure) => delegate_content(host, *closure, None)?,
        [map] if map.is(heap, Class::Map) => *map,
        [map, closure] if map.is(heap, Class::Map) && is_closure(host, *closure) => {
            let merged = host.heap_mut().map(Class::LinkedHashMap, Table::default());
            host.keep(merged);
            let content = delegate_content(host, *closure, None)?;
            for source in [*map, content] {
                for entry in items_of(host, source)? {
                    let Some(Object::Entry(parts)) = host.object(entry) else {
                        return host.unsupported("this map in a JSON builder");
                    };
                    let (key, value) = (parts.key, entry_value(host.heap(), entry));
                    map_put(host, merged, key, value)?;
                }
            }
            merged
        }
        [items, closure] if items.is(heap, Class::Iterable) && is_closure(host, *closure) => {
            each_content(host, *items, *closure)?
        }
        _ => {
            return Err(json_error(
                "Expected no arguments, a single map, a single closure, or a map and closure as \
                 arguments.",
            ));
        }
    };
    host.keep(value);
    let content = host.heap_mut().map(Class::LinkedHashMap, Table::default());
    host.keep(content);
    let key = host.string(name);
    map_put(host, content, key, value)?;
    Ok(set_content(host, builder, content))
}

/// A call in a closure of a builder, which `JsonDelegate.invokeMethod` turns
/// into an entry of its map.
fn add_to_delegate(host: &mut dyn Host, map: Value, name: &str, args: &[Value]) -> Result<Value> {
    let heap = host.heap();
    let value = match args {
        [value] => *value,
        [items, closure] if items.is(heap, Class::Collection) && is_closure(host, *closure) => {
            each_content(host, *items, *closure)?
        }
        [items, closure] if items.is(heap, Class::Iterable) && is_closure(host, *closure) => {
            return host.unsupported("iterables that are no collections in a JSON builder");
        }
        _ => host.heap_mut().allocate(Object::List(List {
            class: Class::ArraysList,
            items: args.to_vec(),
            changes: 0,
        })),
    };
    host.keep(value);
    let key = host.string(name);
    map_put(host, map, key, value)?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(text: &str) -> Vec<u16> {
        units(text).collect()
    }

    #[test]
    fn numbers_get_the_class_that_groovy_gives_them() {
        assert!(fits(&chars("2147483647"), "2147483647", "-2147483648"));
        assert!(!fits(&chars("2147483648"), "2147483647", "-2147483648"));
        assert!(fits(&chars("-2147483648"), "2147483647", "-2147483648"));
        assert!(fits(&chars("0000000009"), "2147483647", "-2147483648"));
        assert_eq!(parse_long(&chars("-9223372036854775808")), i64::MIN);
        assert_eq!(parse_long(&chars("-2147483648")) as i32, i32::MIN);
    }

    #[test]
    fn escapes_are_decoded_or_refused() {
        let decoded = decode_escapes(&chars(r#"a\"b\\c\/d\né"#)).expect("valid");
        assert_eq!(decoded.to_output(), "a\"b\\c/d\né");
        assert!(decode_escapes(&chars(r"\x")).is_none());
        assert!(decode_escapes(&chars(r"\u12")).is_none());
        assert!(decode_escapes(&chars(r"\")).is_none());
    }

    #[test]
    fn only_numbers_of_json_are_pretty_printed() {
        for good in ["0", "-0", "1.50", "1E3", "1e-2", "10"] {
            assert!(is_json_number(&chars(good)), "{good}");
        }
        for bad in ["01", "1.", ".5", "-", "1e", "1-2", "1.2.3"] {
            assert!(!is_json_number(&chars(bad)), "{bad}");
        }
    }
}
