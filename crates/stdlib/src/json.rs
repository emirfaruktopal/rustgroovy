//! `groovy.json`: `JsonSlurper`, `JsonOutput`, `JsonBuilder` and
//! `JsonGenerator`. The parser,
//! the writer and `prettyPrint` follow the code of Groovy 6.0.1 step by step,
//! because their results for malformed text depend on its details. Where that
//! code fails in ways that are not ported, the script stops as unsupported.

use std::rc::Rc;
use std::str::FromStr;

use num_bigint::BigInt;
use rustgroovy_runtime::calendar::OldTime;
use rustgroovy_runtime::gregorian::Calendar;
use rustgroovy_runtime::{
    BigDecimal, Class, ClosureKind, Fault, Host, Json, JsonOptions, LOCALES, List, Object, Result,
    Table, Text, Time, Value, Zone, decapitalized, double_to_string, entry_value, float_to_string,
    has_method, items_of, map_put, to_java_text, to_text,
};

use crate::calendar;
use crate::callback::is_closure;
use crate::closure::call_delegated;
use crate::date_format;
use crate::time::constant;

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

/// `new JsonSlurper()`, `new JsonBuilder(...)` and `new JsonGenerator.Options()`.
pub fn new_json(host: &mut dyn Host, class: Class, args: &[Value]) -> Result<Option<Value>> {
    let json = match (class, args) {
        (Class::JsonSlurper, []) => Json::Slurper,
        (Class::JsonOptions, []) => Json::Options(Rc::default()),
        (Class::JsonBuilder, []) => Json::Builder(Value::Null, Value::Null),
        (Class::JsonBuilder, [generator]) if generator.is(host.heap(), Class::JsonGenerator) => {
            Json::Builder(Value::Null, *generator)
        }
        (Class::JsonBuilder, [content]) => Json::Builder(*content, Value::Null),
        (Class::JsonBuilder, [content, generator])
            if generator.is(host.heap(), Class::JsonGenerator) =>
        {
            Json::Builder(*content, *generator)
        }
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
    let json = json.clone();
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
        Json::Builder(content, generator) => match (name, args) {
            ("toString", []) => {
                let options = options_of(host, generator);
                let text = to_json(host, &options, content)?;
                Ok(Some(host.string(text)))
            }
            ("toPrettyString", []) => {
                let options = options_of(host, generator);
                let text = to_json(host, &options, content)?;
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
        Json::Options(options) => match change_options(host, options, name, args)? {
            Some(json @ Json::Generator(_)) => {
                Ok(Some(host.heap_mut().allocate(Object::Json(json))))
            }
            Some(changed) => {
                if let Some(Object::Json(json)) = host.heap_mut().object_mut(receiver) {
                    *json = changed;
                }
                Ok(Some(receiver))
            }
            None if has_method(host.heap(), receiver, name, args) => Err(unsupported()),
            None => Ok(None),
        },
        Json::Generator(options) => match (name, args) {
            ("toJson", [value]) => {
                let text = to_json(host, &options, *value)?;
                Ok(Some(host.string(text)))
            }
            ("isExcludingValues", [value]) => {
                Ok(Some(Value::Boolean(excludes(host, &options, *value))))
            }
            ("isExcludingFieldsNamed", [name]) if name.is(host.heap(), Class::String) => {
                let name = to_text(host, *name)?;
                let excluded = options.excluded_names.contains(&name);
                Ok(Some(Value::Boolean(excluded)))
            }
            _ if has_method(host.heap(), receiver, name, args) => Err(unsupported()),
            _ => Ok(None),
        },
    }
}

/// The options of a generator, or those of `JsonOutput` for null.
fn options_of(host: &dyn Host, generator: Value) -> Rc<JsonOptions> {
    match host.object(generator) {
        Some(Object::Json(Json::Generator(options))) => Rc::clone(options),
        _ => Rc::default(),
    }
}

/// The methods of `JsonGenerator.Options`: the options after the call, or for
/// `build()`, the generator.
fn change_options(
    host: &mut dyn Host,
    mut options: Rc<JsonOptions>,
    name: &str,
    args: &[Value],
) -> Result<Option<Json>> {
    let new = Rc::make_mut(&mut options);
    match (name, args) {
        ("build", []) => return Ok(Some(Json::Generator(options))),
        ("excludeNulls", []) => new.exclude_nulls = true,
        ("disableUnicodeEscaping", []) => new.disable_unicode_escaping = true,
        ("addConverter", [Value::Class(class), closure]) if is_closure(host, *closure) => {
            check_converter(host, *class, *closure)?;
            // Groovy moves a class that it already knows to the end.
            new.converters.retain(|(known, _)| known != class);
            new.converters.push((*class, *closure));
        }
        ("addConverter", [Value::Null, _]) => {
            return Err(Fault::null_pointer("Type parameter must not be null"));
        }
        ("addConverter", [Value::Class(_), Value::Null]) => {
            return Err(Fault::null_pointer("Closure parameter must not be null"));
        }
        ("dateFormat", [pattern]) if pattern.is(host.heap(), Class::CharSequence) => {
            new.date_pattern = Some(date_pattern(host, *pattern)?);
        }
        ("dateFormat", [pattern, locale]) if pattern.is(host.heap(), Class::CharSequence) => {
            match host.object(*locale) {
                // In `ROOT`, the long names of days and months are short.
                Some(Object::Time(Time::Locale(locale)))
                    if LOCALES[usize::from(*locale)].0 != "ROOT" => {}
                _ if *locale == Value::Null => {
                    return Err(Fault::bare("java.lang.NullPointerException"));
                }
                _ => return Ok(None),
            }
            new.date_pattern = Some(date_pattern(host, *pattern)?);
        }
        ("timezone", [id]) if id.is(host.heap(), Class::CharSequence) => {
            let id = to_text(host, *id)?.to_output();
            new.zone = Zone::of_time_zone(&id).map(Rc::new);
        }
        ("dateFormat" | "timezone", [Value::Null]) => {
            return Err(Fault::bare("java.lang.NullPointerException"));
        }
        ("excludeFieldsByName", _) => {
            let Some(names) = one_or_more(host, args, Class::CharSequence)? else {
                return Ok(None);
            };
            for name in names {
                new.excluded_names.push(to_text(host, name)?);
            }
        }
        ("excludeFieldsByType", _) => {
            let Some(types) = one_or_more(host, args, Class::Class)? else {
                return Ok(None);
            };
            for class in types {
                if let Value::Class(class) = class {
                    new.excluded_types.push(class);
                }
            }
        }
        _ => return Ok(None),
    }
    Ok(Some(Json::Options(options)))
}

/// The milliseconds since 1970 of a `Date` or a `Calendar`.
fn millis_of(time: &Time) -> Option<i64> {
    match time {
        Time::Moment(millis) => Some(*millis),
        Time::Calendar(calendar) => Some(calendar.millis),
        _ => None,
    }
}

fn date_pattern(host: &mut dyn Host, pattern: Value) -> Result<Rc<str>> {
    let pattern = to_text(host, pattern)?.to_output();
    date_format::check(&pattern)?;
    Ok(pattern.into())
}

/// The items of a list or of arguments without nulls, or `None` if some do
/// not have the class.
fn one_or_more(host: &mut dyn Host, args: &[Value], class: Class) -> Result<Option<Vec<Value>>> {
    let mut items = match args {
        [Value::Null] => return Ok(None),
        [items] if items.is(host.heap(), Class::Iterable) => items_of(host, *items)?,
        [array] if matches!(host.object(*array), Some(Object::Array(_))) => items_of(host, *array)?,
        _ => args.to_vec(),
    };
    items.retain(|item| *item != Value::Null);
    let fits = items.iter().all(|item| item.is(host.heap(), class));
    Ok(fits.then_some(items))
}

fn check_converter(host: &dyn Host, class: Class, closure: Value) -> Result<()> {
    let params = match closure.as_closure(host.heap()).map(|closure| &closure.kind) {
        Some(ClosureKind::Code { index, .. }) => host.closure_params(*index),
        _ => return host.unsupported("this closure as a converter"),
    };
    let expected = |place: &str, class: Class| {
        let kind = match class {
            _ if class.is_primitive() => "",
            _ if class.is_interface() => "interface ",
            _ => "class ",
        };
        let name = class.name();
        let message = format!("Expected {place} parameter to be of type: {kind}{name}");
        Err(Fault::illegal_argument(message))
    };
    match params[..] {
        [] if value_max_params(host, closure) == 0 => Err(Fault::illegal_argument(
            "Closure must accept at least one parameter",
        )),
        [first, ..] if !class.extends(first) => expected("first", class),
        [_, second, ..] if !Class::String.extends(second) => expected("second", Class::String),
        _ => Ok(()),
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
            let text = to_json(host, &JsonOptions::default(), *value)?;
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
        if self.depth > MAX_DEPTH {
            Err(Stop::Fault(too_deep()))
        } else {
            Ok(())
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

fn to_json(host: &mut dyn Host, options: &JsonOptions, value: Value) -> Result<Text> {
    let kept = host.kept();
    let mut out = Vec::new();
    let result = if excludes(host, options, value) {
        Ok(())
    } else {
        convert(host, options, None, value, &mut out)
    };
    host.release(kept);
    result.map(|()| Text::from_units(out))
}

/// Whether to leave out a value.
fn excludes(host: &dyn Host, options: &JsonOptions, value: Value) -> bool {
    if value == Value::Null {
        return options.exclude_nulls;
    }
    let mut types = options.excluded_types.iter();
    types.any(|class| value.is(host.heap(), *class))
}

/// Writes a value, or what a converter makes of it. `key` is the property or
/// the key in a map that has the value.
fn convert(
    host: &mut dyn Host,
    options: &JsonOptions,
    key: Option<&Text>,
    value: Value,
    out: &mut Vec<u16>,
) -> Result<()> {
    let mut converters = options.converters.iter();
    let converter = converters.find(|(class, _)| value.is(host.heap(), *class));
    let Some((_, closure)) = converter else {
        return write(host, options, value, out);
    };
    host.check_stack()?;
    let mut args = vec![value];
    if value_max_params(host, *closure) > 1 {
        let key = key.map_or(Value::Null, |key| host.string(key.clone()));
        host.keep(key);
        args.push(key);
    }
    let converted = host.call(*closure, &args)?;
    if converted == Value::Null {
        return Err(Fault::null_pointer(
            "Cannot invoke \"Object.getClass()\" because \"object\" is null",
        ));
    }
    host.keep(converted);
    write(host, options, converted, out)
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

/// `CharBuf.addJsonEscapedString` for text that is not empty. `raw` leaves
/// characters outside ASCII as they are.
fn push_escaped(out: &mut Vec<u16>, text: impl IntoIterator<Item = u16>, raw: bool) {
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
            _ if c < 32 || (c > 126 && !raw) => push(out, &format!("\\u{c:04x}")),
            _ => out.push(c),
        }
    }
    out.push('"' as u16);
}

fn push_text(out: &mut Vec<u16>, text: &Text, raw: bool) {
    if text.is_empty() {
        push(out, "\"\"")
    } else {
        push_escaped(out, text.units(), raw)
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

fn write(
    host: &mut dyn Host,
    options: &JsonOptions,
    value: Value,
    out: &mut Vec<u16>,
) -> Result<()> {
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
            push_escaped(out, [c], options.disable_unicode_escaping);
            return Ok(());
        }
        Value::Class(_) | Value::Script => return host.unsupported("this value in JSON"),
        Value::Object(_) => return write_object(host, options, value, out),
    };
    push(out, &text);
    Ok(())
}

fn write_object(
    host: &mut dyn Host,
    options: &JsonOptions,
    value: Value,
    out: &mut Vec<u16>,
) -> Result<()> {
    let class = value.class(host.heap()).unwrap_or(Class::Object);
    match host.object(value) {
        Some(Object::String(_) | Object::GString(_) | Object::Buffer(_)) => {
            let text = to_text(host, value)?;
            push_text(out, &text, options.disable_unicode_escaping);
        }
        Some(Object::BigInteger(_) | Object::BigDecimal(_)) => {
            let text = to_java_text(host, value)?;
            out.extend(text.units());
        }
        Some(Object::Time(time)) if let Some(millis) = millis_of(time) => {
            calendar::update(host, value, Calendar::read);
            let zone = options.zone.clone().unwrap_or_else(|| Zone::gmt().into());
            let pattern = options.date_pattern.as_deref();
            let pattern = pattern.unwrap_or("yyyy-MM-dd'T'HH:mm:ssZ");
            // Groovy does not escape what the pattern makes.
            out.push('"' as u16);
            push(
                out,
                &date_format::write(pattern, &OldTime::new(millis, &zone))?,
            );
            out.push('"' as u16);
        }
        Some(Object::Map(_) | Object::MapWithDefault { .. }) => {
            write_map(host, options, value, out)?;
        }
        Some(Object::Entry(entry)) => {
            let (key, entry_value) = (entry.key, entry_value(host.heap(), value));
            out.push('{' as u16);
            write_member(host, options, &"key".into(), key, out)?;
            write_member(host, options, &"value".into(), entry_value, out)?;
            out.push('}' as u16);
        }
        Some(Object::Closure(_)) if class == Class::Closure => {
            let content = delegate_content(host, value, None)?;
            write_map(host, options, content, out)?;
        }
        Some(Object::Instance(_)) if host.heap().java_collection(value).is_some() => {
            let copy = host.copy_java(value)?;
            write(host, options, copy, out)?;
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
            write_items(host, options, value, out)?;
        }
        Some(Object::Instance(_))
            if class.extends(Class::Iterable) || class.extends(Class::iterator()) =>
        {
            write_items(host, options, value, out)?;
        }
        Some(Object::Instance(_)) if class.index().is_some() && !class.extends(Class::Map) => {
            let properties = host.properties(value)?;
            out.push('{' as u16);
            for (name, value) in properties {
                write_member(host, options, &name.as_str().into(), value, out)?;
            }
            out.push('}' as u16);
        }
        Some(Object::Time(_)) if !time_getters(class).is_empty() => {
            write_time(host, options, value, class, out)?;
        }
        _ => {
            let class = class.name();
            return host.unsupported(&format!("writing objects of {class} as JSON"));
        }
    }
    Ok(())
}

fn write_items(
    host: &mut dyn Host,
    options: &JsonOptions,
    items: Value,
    out: &mut Vec<u16>,
) -> Result<()> {
    let class = items.class(host.heap());
    let is_primitive = class.is_some_and(Class::is_primitive_array);
    out.push('[' as u16);
    for item in kept_items(host, items)? {
        if !is_primitive && excludes(host, options, item) {
            continue;
        }
        if out.last() != Some(&('[' as u16)) {
            out.push(',' as u16);
        }
        if is_primitive {
            write(host, options, item, out)?
        } else {
            convert(host, options, None, item, out)?
        }
    }
    out.push(']' as u16);
    Ok(())
}

fn write_map(
    host: &mut dyn Host,
    options: &JsonOptions,
    map: Value,
    out: &mut Vec<u16>,
) -> Result<()> {
    out.push('{' as u16);
    for entry in kept_items(host, map)? {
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
        write_member(host, options, &name, value, out)?;
    }
    out.push('}' as u16);
    Ok(())
}

/// Writes a property or an entry of a map unless it is excluded.
fn write_member(
    host: &mut dyn Host,
    options: &JsonOptions,
    name: &Text,
    value: Value,
    out: &mut Vec<u16>,
) -> Result<()> {
    if excludes(host, options, value) || options.excluded_names.contains(name) {
        return Ok(());
    }
    push_name(options, name, out);
    convert(host, options, Some(name), value, out)
}

fn push_name(options: &JsonOptions, name: &Text, out: &mut Vec<u16>) {
    if out.last() != Some(&('{' as u16)) {
        out.push(',' as u16);
    }
    push_text(out, name, options.disable_unicode_escaping);
    out.push(':' as u16);
}

/// The getters of a class of `java.time` in the order of their properties.
/// `getChronology`, `getEra` and `getUnits` do not exist here.
fn time_getters(class: Class) -> &'static [&'static str] {
    match class {
        Class::LocalDate => &[
            "getChronology",
            "getDayOfMonth",
            "getDayOfWeek",
            "getDayOfYear",
            "getEra",
            "isLeapYear",
            "getMonth",
            "getMonthValue",
            "getYear",
        ],
        Class::LocalDateTime => &[
            "getChronology",
            "getDayOfMonth",
            "getDayOfWeek",
            "getDayOfYear",
            "getHour",
            "getMinute",
            "getMonth",
            "getMonthValue",
            "getNano",
            "getSecond",
            "getYear",
        ],
        Class::Instant => &["getEpochSecond", "getNano"],
        Class::LocalTime => &["getHour", "getMinute", "getNano", "getSecond"],
        Class::Duration => &["getNano", "isNegative", "getSeconds", "getUnits", "isZero"],
        Class::Period => &[
            "getChronology",
            "getDays",
            "getMonths",
            "isNegative",
            "getUnits",
            "getYears",
            "isZero",
        ],
        _ => &[],
    }
}

fn write_time(
    host: &mut dyn Host,
    options: &JsonOptions,
    time: Value,
    class: Class,
    out: &mut Vec<u16>,
) -> Result<()> {
    out.push('{' as u16);
    for getter in time_getters(class) {
        let name = getter.strip_prefix("is").or(getter.strip_prefix("get"));
        let name: Text = decapitalized(name.unwrap_or(getter)).as_str().into();
        let value = match *getter {
            "getChronology" | "getEra" => {
                let is_era = *getter == "getEra";
                if options.excluded_names.contains(&name) || excludes_unknown(options, is_era)? {
                    continue;
                }
                push_name(options, &name, out);
                if is_era {
                    let year = host.invoke(time, "getYear", &[])?;
                    let is_common = matches!(year, Value::Integer(year) if year > 0);
                    push(out, if is_common { "\"CE\"" } else { "\"BCE\"" });
                    continue;
                }
                out.push('{' as u16);
                for (name, value) in [("calendarType", "iso8601"), ("id", "ISO")] {
                    let value = host.string(value);
                    host.keep(value);
                    write_member(host, options, &name.into(), value, out)?;
                }
                write_member(host, options, &"isoBased".into(), Value::Boolean(true), out)?;
                out.push('}' as u16);
                continue;
            }
            "getUnits" => {
                let units: &[&str] = match class {
                    Class::Duration => &["SECONDS", "NANOS"],
                    _ => &["YEARS", "MONTHS", "DAYS"],
                };
                let mut items = Vec::new();
                for unit in units {
                    items.extend(constant(host, Class::ChronoUnit, unit));
                }
                host.heap_mut().allocate(Object::List(List {
                    class: Class::UnmodifiableList,
                    items,
                    changes: 0,
                }))
            }
            _ => host.invoke(time, getter, &[])?,
        };
        host.keep(value);
        write_member(host, options, &name, value, out)?;
    }
    out.push('}' as u16);
    Ok(())
}

/// Whether to leave out an `IsoEra`, or else an `IsoChronology`. Neither class
/// exists here, but both extend the same classes as others do.
fn excludes_unknown(options: &JsonOptions, is_era: bool) -> Result<bool> {
    let extends = |class: Class| {
        if is_era {
            class != Class::Month && Class::Month.extends(class)
        } else {
            matches!(class, Class::Object | Class::Comparable)
                || class.name() == "java.io.Serializable"
        }
    };
    let mut converters = options.converters.iter();
    if options.excluded_types.iter().any(|class| extends(*class)) {
        return Ok(true);
    }
    if converters.any(|(class, _)| extends(*class)) {
        Err(Fault::unsupported(
            "converting the chronology or era of a date for JSON",
        ))
    } else {
        Ok(false)
    }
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
                push_text(&mut out, &Text::from_units(text), false);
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
    if let Some(Object::Json(Json::Builder(old, _))) = host.heap_mut().object_mut(builder) {
        *old = content;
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
