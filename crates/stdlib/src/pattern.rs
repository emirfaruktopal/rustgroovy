//! Regular expressions: patterns, matchers and the methods of strings that use
//! them.

use std::rc::Rc;

use rustgroovy_regex::Regex;
use rustgroovy_runtime::{
    Array, Class, Fault, Host, Matcher, Object, Result, Text, TextBuilder, Value, compile, to_text,
};

use crate::callback::is_closure;

/// The pattern in an argument: a `Pattern`, or a string if `name` accepts it.
fn pattern(host: &mut dyn Host, value: Value) -> Result<Option<Rc<Regex>>> {
    if let Some(Object::Pattern(regex)) = host.object(value) {
        return Ok(Some(regex.clone()));
    }
    if !value.is_text(host.heap()) {
        return Ok(None);
    }
    let text = to_text(host, value)?;
    compile(&text).map(Some)
}

/// `~text`
pub fn new_pattern(host: &mut dyn Host, value: Value) -> Result<Value> {
    if value == Value::Null {
        return host.unsupported("a pattern from null");
    }
    let text = to_text(host, value)?;
    let regex = compile(&text)?;
    Ok(host.heap_mut().allocate(Object::Pattern(regex)))
}

/// `text =~ pattern`
pub fn new_matcher(host: &mut dyn Host, text: Value, regex: Value) -> Result<Value> {
    if text == Value::Null || regex == Value::Null {
        return host.unsupported("matching null");
    }
    let text = to_text(host, text)?;
    let regex = match host.object(regex) {
        Some(Object::Pattern(regex)) => regex.clone(),
        _ => compile(&to_text(host, regex)?)?,
    };
    let matcher = Matcher::new(regex, text);
    Ok(host.heap_mut().allocate(Object::Matcher(Box::new(matcher))))
}

/// `text ==~ pattern`
pub fn matches(host: &mut dyn Host, text: Value, regex: Value) -> Result<bool> {
    if text == Value::Null || regex == Value::Null {
        return Ok(false);
    }
    let text = to_text(host, text)?;
    let regex = match host.object(regex) {
        Some(Object::Pattern(regex)) => regex.clone(),
        _ => compile(&to_text(host, regex)?)?,
    };
    Ok(regex.matches(&text).is_some())
}

/// Makes a `String[]`.
pub(crate) fn string_array(host: &mut dyn Host, parts: Vec<Text>) -> Value {
    let items = parts.into_iter().map(|part| host.string(part)).collect();
    host.heap_mut().allocate(Object::Array(Array {
        class: Class::StringArray,
        items,
    }))
}

/// Calls a method of a string that takes a pattern, or returns `None` if it is
/// not implemented.
pub(crate) fn call_on_text(
    host: &mut dyn Host,
    text: &Text,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    if !matches!(
        name,
        "find"
            | "findAll"
            | "replaceAll"
            | "replaceFirst"
            | "matches"
            | "split"
            | "eachMatch"
            | "minus"
    ) {
        return Ok(None);
    }
    let [first, rest @ ..] = args else {
        return Ok(None);
    };
    if name == "minus" && !first.is(host.heap(), Class::Pattern) {
        return Ok(None);
    }
    if name == "split" && !first.is_text(host.heap()) {
        return Ok(None);
    }
    let Some(regex) = pattern(host, *first)? else {
        return Ok(None);
    };
    let closure = match rest {
        [closure] if is_closure(host, *closure) => Some(*closure),
        _ => None,
    };
    let matcher = Matcher::new(regex, text.clone());
    Ok(Some(match (name, rest) {
        ("matches", []) => {
            let mut matcher = matcher;
            Value::Boolean(matcher.matches())
        }
        ("minus", []) => replace(host, matcher, Replacement::Text(Text::from("")), false)?,
        ("split", []) => {
            let parts = split(matcher, 0);
            string_array(host, parts)
        }
        ("split", [Value::Integer(limit)]) => {
            let parts = split(matcher, *limit);
            string_array(host, parts)
        }
        ("replaceAll" | "replaceFirst", [with]) => {
            let with = match closure {
                Some(closure) => Replacement::Closure(closure),
                None if with.is_text(host.heap()) => Replacement::Text(to_text(host, *with)?),
                None => return Ok(None),
            };
            replace(host, matcher, with, name == "replaceAll")?
        }
        ("find" | "findAll" | "eachMatch", _) if rest.is_empty() || closure.is_some() => {
            if name == "eachMatch" && closure.is_none() {
                return Ok(None);
            }
            find(host, matcher, name, closure)?
        }
        _ => return Ok(None),
    }))
}

fn find(
    host: &mut dyn Host,
    matcher: Matcher,
    name: &str,
    closure: Option<Value>,
) -> Result<Value> {
    let matcher = host.heap_mut().allocate(Object::Matcher(Box::new(matcher)));
    host.keep(matcher);
    let result = host.new_list();
    while host.matcher_mut(matcher).find() {
        let item = match closure {
            Some(closure) => {
                let found = host.last_match(matcher);
                host.keep(found);
                host.call(closure, &[found])?
            }
            None => whole_match(host, matcher),
        };
        if name == "find" {
            return Ok(item);
        }
        host.heap_mut().push(result, item);
    }
    Ok(match name {
        "findAll" => result,
        // `eachMatch` returns the string, which the caller knows.
        _ => Value::Null,
    })
}

fn whole_match(host: &mut dyn Host, matcher: Value) -> Value {
    let text = host.matcher_mut(matcher).group(0);
    text.map_or(Value::Null, |text| host.string(text))
}

enum Replacement {
    Text(Text),
    Closure(Value),
}

/// Replaces the first match or all of them.
fn replace(host: &mut dyn Host, matcher: Matcher, with: Replacement, all: bool) -> Result<Value> {
    let text = matcher.text.clone();
    let value = host.heap_mut().allocate(Object::Matcher(Box::new(matcher)));
    host.keep(value);
    let mut out = TextBuilder::new();
    let mut copied = 0;
    while host.matcher_mut(value).find() {
        let matcher = host.matcher_mut(value);
        let Some(Some((start, end))) = matcher
            .groups
            .as_ref()
            .and_then(|groups| groups.first().copied())
        else {
            break;
        };
        out.push_text(&text.slice(copied, start));
        match &with {
            Replacement::Text(with) => expand(matcher, with, &mut out)?,
            Replacement::Closure(closure) => {
                let found = host.last_match(value);
                host.keep(found);
                let with = host.call(*closure, &[found])?;
                host.keep(with);
                out.push_text(&to_text(host, with)?);
            }
        }
        copied = end;
        if !all {
            break;
        }
    }
    out.push_text(&text.slice(copied, text.len()));
    Ok(host.string(out.finish()))
}

/// Adds a replacement in which `$1` and `${name}` stand for groups.
fn expand(matcher: &Matcher, with: &Text, out: &mut TextBuilder) -> Result<()> {
    const DOLLAR: u16 = 0x24;
    const BACKSLASH: u16 = 0x5c;
    let units: Vec<u16> = with.units().collect();
    let digit = |at: usize| {
        let unit = units
            .get(at)
            .copied()
            .and_then(|unit| u8::try_from(unit).ok());
        unit.filter(u8::is_ascii_digit)
            .map(|unit| usize::from(unit - b'0'))
    };
    let mut at = 0;
    while at < units.len() {
        match units[at] {
            BACKSLASH => {
                at += 1;
                let unit = units
                    .get(at)
                    .ok_or_else(|| Fault::illegal_argument("character to be escaped is missing"))?;
                out.push_unit(*unit);
                at += 1;
            }
            DOLLAR => {
                at += 1;
                if at == units.len() {
                    return Err(Fault::illegal_argument(
                        "Illegal group reference: group index is missing",
                    ));
                }
                let group = if units[at] == 0x7b {
                    let name: String = units[at + 1..]
                        .iter()
                        .map_while(|unit| {
                            let unit = u8::try_from(*unit).ok()?;
                            unit.is_ascii_alphanumeric().then_some(char::from(unit))
                        })
                        .collect();
                    at += 1 + name.len();
                    if name.is_empty() {
                        return Err(Fault::illegal_argument(
                            "named capturing group is missing trailing '}'",
                        ));
                    }
                    if units.get(at) != Some(&0x7d) {
                        return Err(Fault::illegal_argument(
                            "named capturing group is missing trailing '}'",
                        ));
                    }
                    if name.starts_with(|c: char| c.is_ascii_digit()) {
                        return Err(Fault::illegal_argument(format!(
                            "capturing group name {{{name}}} starts with digit character"
                        )));
                    }
                    at += 1;
                    matcher.pattern.group(&name).ok_or_else(|| {
                        Fault::illegal_argument(format!("No group with name {{{name}}}"))
                    })?
                } else {
                    let Some(mut group) = digit(at) else {
                        return Err(Fault::illegal_argument("Illegal group reference"));
                    };
                    at += 1;
                    let count = matcher.pattern.group_count();
                    if group > count {
                        return Err(Fault::out_of_bounds(format!("No group {group}")));
                    }
                    while let Some(next) = digit(at) {
                        if group * 10 + next > count {
                            break;
                        }
                        group = group * 10 + next;
                        at += 1;
                    }
                    group
                };
                if let Some(text) = matcher.group(group) {
                    out.push_text(&text);
                }
            }
            unit => {
                out.push_unit(unit);
                at += 1;
            }
        }
    }
    Ok(())
}

/// What `String.split` of Java returns.
fn split(mut matcher: Matcher, limit: i32) -> Vec<Text> {
    let text = matcher.text.clone();
    let mut parts = Vec::new();
    let mut start = 0;
    while (limit <= 0 || parts.len() + 1 < limit as usize) && matcher.find() {
        let found = matcher.groups.as_ref().and_then(|groups| groups[0]);
        let Some((from, to)) = found else {
            break;
        };
        // An empty match at the beginning does not split.
        if to == 0 {
            continue;
        }
        parts.push(text.slice(start, from));
        start = to;
    }
    if parts.is_empty() {
        return vec![text];
    }
    parts.push(text.slice(start, text.len()));
    if limit == 0 {
        while parts.last().is_some_and(Text::is_empty) {
            parts.pop();
        }
    }
    parts
}

fn no_match() -> Box<Fault> {
    Fault::exception("java.lang.IllegalStateException", "No match found")
}

/// Calls a method of a matcher, or returns `None` if it is not implemented.
pub(crate) fn call_matcher(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let matcher = host.matcher_mut(receiver);
    Ok(Some(match (name, args) {
        ("find", []) => Value::Boolean(matcher.find()),
        ("find", [Value::Integer(from)]) => {
            let Some(from) = usize::try_from(*from)
                .ok()
                .filter(|from| *from <= matcher.text.len())
            else {
                return Err(Fault::out_of_bounds("Illegal start index"));
            };
            matcher.reset();
            matcher.next = Some(from);
            Value::Boolean(matcher.find())
        }
        ("matches", []) => Value::Boolean(matcher.matches()),
        ("lookingAt", []) => Value::Boolean(matcher.looking_at()),
        ("reset", []) => {
            matcher.reset();
            receiver
        }
        ("hasGroup", []) => Value::Boolean(matcher.pattern.group_count() > 0),
        ("groupCount", []) => Value::Integer(matcher.pattern.group_count() as i32),
        ("getCount" | "size", []) => {
            matcher.reset();
            let mut count = 0;
            while matcher.find() {
                count += 1;
            }
            if name == "size" {
                Value::Long(count)
            } else {
                Value::Integer(count as i32)
            }
        }
        ("pattern", []) => {
            let pattern = matcher.pattern.clone();
            host.heap_mut().allocate(Object::Pattern(pattern))
        }
        ("group" | "start" | "end", args) => {
            let group = match args {
                [] => 0,
                [Value::Integer(n)] => {
                    if matcher.groups.is_none() {
                        return Err(no_match());
                    }
                    let count = matcher.pattern.group_count();
                    match usize::try_from(*n) {
                        Ok(n) if n <= count => n,
                        _ => return Err(Fault::out_of_bounds(format!("No group {n}"))),
                    }
                }
                [group] if group.is_text(host.heap()) => {
                    let group = to_text(host, *group)?.to_output();
                    let matcher = host.matcher_mut(receiver);
                    if matcher.groups.is_none() {
                        return Err(no_match());
                    }
                    matcher.pattern.group(&group).ok_or_else(|| {
                        Fault::illegal_argument(format!("No group with name <{group}>"))
                    })?
                }
                _ => return Ok(None),
            };
            let matcher = host.matcher_mut(receiver);
            let Some(groups) = &matcher.groups else {
                return Err(no_match());
            };
            let (start, end) =
                groups[group].map_or((-1, -1), |(start, end)| (start as i32, end as i32));
            match name {
                "start" => Value::Integer(start),
                "end" => Value::Integer(end),
                _ => match matcher.group(group) {
                    Some(text) => host.string(text),
                    None => Value::Null,
                },
            }
        }
        ("replaceAll" | "replaceFirst", [with]) if with.is_text(host.heap()) => {
            let with = Replacement::Text(to_text(host, *with)?);
            let matcher = host.matcher_mut(receiver);
            matcher.reset();
            let copy = matcher.clone();
            let all = name == "replaceAll";
            let result = replace(host, copy, with, all)?;
            // The matcher stays where the last search ended.
            let matcher = host.matcher_mut(receiver);
            while matcher.find() && all {}
            result
        }
        _ => return Ok(None),
    }))
}

/// Calls a method of a pattern, or returns `None` if it is not implemented.
pub(crate) fn call_pattern(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    Ok(Some(match (name, args) {
        ("pattern", []) => {
            let text = to_text(host, receiver)?;
            host.string(text)
        }
        ("matcher", [text]) if text.is_text(host.heap()) => new_matcher(host, *text, receiver)?,
        ("isCase", [value]) => Value::Boolean(matches(host, *value, receiver)?),
        _ => return Ok(None),
    }))
}
