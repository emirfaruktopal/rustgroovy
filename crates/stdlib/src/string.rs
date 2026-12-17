use rustgroovy_runtime::{
    Class, Fault, Heap, Operator, Result, Text, TextBuilder, Value, binary, parse_number,
};

/// Calls a method on a string, or returns `None` if it is not implemented.
pub(crate) fn call(
    heap: &mut Heap,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let text = receiver.to_text(heap);
    let result = match args {
        [] => without_args(heap, receiver, &text, name)?,
        [arg] if arg.is_text(heap) => {
            let arg = arg.to_text(heap);
            with_text(heap, receiver, &text, name, &arg)
        }
        [Value::Integer(n)] => with_number(heap, &text, name, *n)?,
        [a, b] if a.is_text(heap) && b.is_text(heap) => {
            let (a, b) = (a.to_text(heap), b.to_text(heap));
            match name {
                "replace" => Some(heap.string(replace(&text, &a, &b))),
                _ => None,
            }
        }
        [a, Value::Integer(n)] if a.is_text(heap) => {
            let a = a.to_text(heap);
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
        [Value::Integer(n), b] if b.is_text(heap) => {
            let padding = b.to_text(heap);
            pad(heap, &text, name, *n, &padding)
        }
        [Value::Character(a), Value::Character(b)] if name == "replace" => {
            let units = text.units().map(|unit| if unit == *a { *b } else { unit });
            Some(heap.string(Text::from_units(units)))
        }
        [Value::Integer(from), Value::Integer(to)]
            if matches!(name, "substring" | "subSequence") =>
        {
            Some(heap.string(substring(&text, (*from).into(), (*to).into())?))
        }
        _ => None,
    };
    Ok(result)
}

fn without_args(
    heap: &mut Heap,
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
        let parsed = parse_number(heap, text, class);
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
        "toString" if receiver.as_string(heap).is_some() => receiver,
        "toUpperCase" | "toLowerCase" => {
            let unicode = text.to_unicode().ok_or_else(unpaired_surrogates)?;
            heap.string(if name == "toUpperCase" {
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
            heap.string(text.slice(start, end))
        }
        "reverse" => {
            let unicode = text.to_unicode().ok_or_else(unpaired_surrogates)?;
            heap.string(unicode.chars().rev().collect::<String>())
        }
        "capitalize" | "uncapitalize" => {
            let Some(first) = text.units().next() else {
                return Ok(Some(heap.string("")));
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
            heap.string(builder.finish())
        }
        _ => return Ok(None),
    }))
}

fn with_text(
    heap: &mut Heap,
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
            heap.string(builder.finish())
        }
        "compareTo" if receiver.as_string(heap).is_some() => Value::Integer(text.java_compare(arg)),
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

fn with_number(heap: &mut Heap, text: &Text, name: &str, n: i32) -> Result<Option<Value>> {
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
        "getAt" => return get_at(heap, text, n).map(Some),
        "substring" => heap.string(substring(text, n.into(), length as i64)?),
        "take" => heap.string(text.slice(0, count)),
        "drop" => heap.string(text.slice(count, length)),
        "repeat" => {
            if n < 0 {
                let message = format!("count is negative: {n}");
                return Err(Fault::exception(
                    "java.lang.IllegalArgumentException",
                    message,
                ));
            }
            let text = heap.string(text.clone());
            return binary(heap, Operator::Multiply, text, Value::Integer(n)).map(Some);
        }
        _ => return Ok(pad(heap, text, name, n, &Text::from(" "))),
    }))
}

/// Adds padding until the string has `width` characters.
fn pad(heap: &mut Heap, text: &Text, name: &str, width: i32, padding: &Text) -> Option<Value> {
    let missing = usize::try_from(width)
        .unwrap_or(0)
        .saturating_sub(text.len());
    let (left, right) = match name {
        "padLeft" => (missing, 0),
        "padRight" => (0, missing),
        "center" => (missing / 2, missing - missing / 2),
        _ => return None,
    };
    if missing > 0 && padding.is_empty() {
        return None;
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
    Some(heap.string(builder.finish()))
}

/// `text[n]`
fn get_at(heap: &mut Heap, text: &Text, n: i32) -> Result<Value> {
    let length = text.len() as i64;
    let mut at = i64::from(n);
    if at < 0 {
        at += length;
    }
    if at < 0 {
        return Err(Fault::exception(
            "java.lang.ArrayIndexOutOfBoundsException",
            format!("Negative array index [{n}] too large for array size {length}"),
        ));
    }
    let item = substring(text, at, at + 1)?;
    Ok(heap.string(item))
}

/// `text[from..to]`, where each bound can be left out of the range.
pub fn slice(
    heap: &mut Heap,
    text: &Text,
    (from, to): (i32, i32),
    (exclude_from, exclude_to): (bool, bool),
) -> Result<Value> {
    // Groovy treats some ranges without items specially, so that their bounds
    // do not matter.
    let neighbors = from.abs_diff(to) == 1 && (from < 0) == (to < 0);
    if from == to && (exclude_from || exclude_to) || neighbors && exclude_from && exclude_to {
        return Ok(heap.string(""));
    }
    let length = text.len() as i64;
    let absolute = |at: i32| i64::from(at) + if at < 0 { length } else { 0 };
    let (from, to) = (absolute(from), absolute(to));
    let (skip_from, skip_to) = (i64::from(exclude_from), i64::from(exclude_to));
    if from <= to {
        let part = substring(text, from + skip_from, to + 1 - skip_to)?;
        return Ok(heap.string(part));
    }
    let part = substring(text, to + skip_to, from + 1 - skip_from)?;
    let part = heap.string(part);
    call(heap, part, "reverse", &[]).map(|text| text.unwrap_or(part))
}

/// Checks the bounds like Java.
fn substring(text: &Text, from: i64, to: i64) -> Result<Text> {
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
