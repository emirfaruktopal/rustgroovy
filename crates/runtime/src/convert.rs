//! Conversions between classes.

use num_bigint::BigInt;

use crate::{
    BigDecimal, Class, Fault, Heap, Object, Result, Text, Value, compare, double_to_string,
    float_to_string, to_int, to_long,
};

/// Converts a value that is assigned to a variable, passed to a parameter or
/// returned from a method of type `class`. `(class) value` does the same.
pub fn cast(heap: &mut Heap, value: Value, class: Class) -> Result<Value> {
    let Some(from) = value.class(heap) else {
        return match class {
            Class::PrimitiveBoolean => Ok(Value::Boolean(false)),
            Class::PrimitiveChar => Err(Fault::unsupported("null as a char")),
            Class::PrimitiveFloat => Ok(Value::Float(f32::NAN)),
            Class::PrimitiveDouble => Ok(Value::Double(f64::NAN)),
            _ if class.is_primitive() => Err(Fault::cast(heap, value, class)),
            _ => Ok(Value::Null),
        };
    };
    if from.extends(class.boxed()) {
        return Ok(value);
    }
    match class {
        Class::String => {
            let text = value.to_text(heap);
            Ok(heap.string(text))
        }
        Class::PrimitiveBoolean => Ok(Value::Boolean(value.is_true(heap))),
        Class::Boolean => Err(Fault::unsupported("converting this value to Boolean")),
        Class::Character | Class::PrimitiveChar => to_character(heap, value),
        Class::Class => Err(Fault::unsupported("finding classes by name")),
        _ if class.boxed().is_number() && class != Class::Number => {
            let number = match single_unit(heap, value) {
                Some(unit) => Value::Integer(unit.into()),
                None if from.is_number() => value,
                None => return Err(cast_error(heap, value, class)),
            };
            to_number(heap, number, class.boxed())
        }
        _ => Err(cast_error(heap, value, class)),
    }
}

/// Groovy turns a `GString` into a `String` before it notices the problem.
fn cast_error(heap: &mut Heap, value: Value, class: Class) -> Box<Fault> {
    let is_number = class == Class::Number && single_unit(heap, value).is_some();
    let value = if value.is_text(heap) && class != Class::GString && !is_number {
        let text = value.to_text(heap);
        heap.string(text)
    } else {
        value
    };
    Fault::cast(heap, value, class)
}

/// The unit of a character or of a string with one character.
fn single_unit(heap: &Heap, value: Value) -> Option<u16> {
    if let Value::Character(unit) = value {
        return Some(unit);
    }
    let text = value.is_text(heap).then(|| value.to_text(heap))?;
    (text.len() == 1).then(|| text.unit(0))
}

fn to_character(heap: &mut Heap, value: Value) -> Result<Value> {
    if let Some(unit) = single_unit(heap, value) {
        return Ok(Value::Character(unit));
    }
    if let Some(n) = to_int(heap, value) {
        return Ok(Value::Character(n as u16));
    }
    let text = value.to_text(heap);
    let text = heap.string(text);
    Err(Fault::cast(heap, text, Class::PrimitiveChar))
}

/// Converts a number to another class of numbers.
pub fn to_number(heap: &mut Heap, value: Value, class: Class) -> Result<Value> {
    let int = |heap: &Heap| to_int(heap, value).unwrap_or(0);
    Ok(match class {
        Class::Byte => Value::Byte(int(heap) as i8),
        Class::Short => Value::Short(int(heap) as i16),
        Class::Integer => Value::Integer(int(heap)),
        Class::Long => Value::Long(to_long(heap, value).unwrap_or(0)),
        Class::Float => Value::Float(to_float(heap, value)),
        Class::Double => {
            let double = crate::to_double(heap, value).unwrap_or(f64::NAN);
            if double.is_infinite() && !matches!(value, Value::Double(_)) {
                return Err(Fault::unsupported(
                    "converting numbers this large to double",
                ));
            }
            Value::Double(double)
        }
        Class::BigInteger => {
            let not_finite = |text: String| {
                let first = text.chars().find(|c| c.is_alphabetic());
                invalid_decimal(&String::from_iter(first))
            };
            match value {
                Value::Float(n) if !n.is_finite() => return Err(not_finite(float_to_string(n))),
                Value::Double(n) if !n.is_finite() => return Err(not_finite(double_to_string(n))),
                _ => {}
            }
            let number = to_decimal(heap, value)?.to_integer()?;
            heap.big_integer(number)
        }
        Class::BigDecimal => {
            let number = to_decimal(heap, value)?;
            heap.big_decimal(number)
        }
        _ => value,
    })
}

fn to_float(heap: &Heap, value: Value) -> f32 {
    match value {
        Value::Float(n) => n,
        Value::Double(n) => n as f32,
        Value::Long(n) => n as f32,
        Value::Object(handle) => match heap.get(handle) {
            Object::BigInteger(n) => BigDecimal::from(n.clone()).to_float(),
            Object::BigDecimal(n) => n.to_float(),
            _ => f32::NAN,
        },
        _ => to_int(heap, value).map_or(f32::NAN, |n| n as f32),
    }
}

/// Converts an argument to the type of a parameter.
pub fn cast_argument(heap: &mut Heap, value: Value, class: Class) -> Result<Value> {
    let fraction = match value {
        Value::Float(n) => f64::from(n),
        Value::Double(n) => n,
        _ => return cast(heap, value, class),
    };
    if class != Class::BigDecimal {
        return cast(heap, value, class);
    }
    // Unlike other conversions, this one keeps the exact value.
    let exact =
        BigDecimal::from_double(fraction).ok_or_else(|| Fault::number_format("Infinite or NaN"))?;
    Ok(heap.big_decimal(exact))
}

/// The exact value of a whole or decimal number. A floating-point number gets
/// the digits it is printed with.
pub(crate) fn to_decimal(heap: &Heap, value: Value) -> Result<BigDecimal> {
    let printed = match value {
        Value::Float(n) => float_to_string(n),
        Value::Double(n) => double_to_string(n),
        Value::Object(handle) => match heap.get(handle) {
            Object::BigInteger(n) => return Ok(n.clone().into()),
            Object::BigDecimal(n) => return Ok(n.clone()),
            _ => return Err(Fault::unsupported("this conversion")),
        },
        _ => return Ok(to_long(heap, value).unwrap_or(0).into()),
    };
    BigDecimal::parse(&printed).ok_or_else(|| Fault::number_format("Infinite or NaN"))
}

/// Converts a `Float` to the `Double` that is printed the same. Other ways to
/// convert it keep the exact value.
pub fn widen_float(value: Value) -> Value {
    match value {
        Value::Float(n) => {
            let printed = float_to_string(n).parse();
            Value::Double(printed.unwrap_or(n.into()))
        }
        _ => value,
    }
}

/// `value as class`
pub fn convert_as(heap: &mut Heap, value: Value, class: Class) -> Result<Value> {
    let Some(from) = value.class(heap) else {
        return match class {
            Class::PrimitiveBoolean => Ok(Value::Boolean(false)),
            _ if class.is_primitive() => Err(Fault::unsupported("`null as` a primitive type")),
            _ => Ok(Value::Null),
        };
    };
    let boxed = class.boxed();
    if from.extends(boxed) {
        return Ok(value);
    }
    if boxed == Class::Boolean {
        return Ok(Value::Boolean(value.is_true(heap)));
    }
    if value.is_text(heap) && (boxed.is_number() || boxed == Class::Character) {
        let text = value.to_text(heap);
        return match boxed {
            Class::Character if text.is_empty() && from == Class::String => Err(Fault::exception(
                "java.lang.StringIndexOutOfBoundsException",
                "Index 0 out of bounds for length 0",
            )),
            Class::Character if from == Class::GStringImpl => cast(heap, value, class),
            Class::Character => Ok(Value::Character(text.unit(0))),
            Class::Number => {
                let text = heap.string(text);
                Err(Fault::cast(heap, text, boxed))
            }
            _ => parse_number(heap, &text, boxed),
        };
    }
    match boxed {
        Class::CharSequence | Class::Comparable => {
            Err(Fault::unsupported("objects that act as an interface"))
        }
        Class::Double if matches!(value, Value::Float(_)) => Ok(widen_float(value)),
        Class::Double => match crate::to_double(heap, value) {
            Some(number) => Ok(Value::Double(number)),
            None => cast(heap, value, boxed),
        },
        _ => cast(heap, value, boxed),
    }
}

/// Reads a number of the given class from text, ignoring white space around it.
pub fn parse_number(heap: &mut Heap, text: &Text, class: Class) -> Result<Value> {
    let text = text.to_output();
    // Java's `trim` removes everything up to the space character.
    let text = text.trim_matches(|c| c <= ' ');
    if !text.is_ascii() {
        return Err(Fault::unsupported("reading numbers with other digits"));
    }
    let invalid = || Fault::number_format(format!("For input string: \"{text}\""));
    Ok(match class {
        Class::Integer => Value::Integer(text.parse().map_err(|_| invalid())?),
        Class::Long => Value::Long(text.parse().map_err(|_| invalid())?),
        Class::Byte | Class::Short => {
            let number: i32 = text.parse().map_err(|_| invalid())?;
            let number = if class == Class::Byte {
                i8::try_from(number).ok().map(Value::Byte)
            } else {
                i16::try_from(number).ok().map(Value::Short)
            };
            number.ok_or_else(|| {
                let message = format!("Value out of range. Value:\"{text}\" Radix:10");
                Fault::number_format(message)
            })?
        }
        Class::Float | Class::Double => {
            let digits = floating_point_text(text)?;
            if class == Class::Float {
                Value::Float(digits.parse().map_err(|_| invalid())?)
            } else {
                Value::Double(digits.parse().map_err(|_| invalid())?)
            }
        }
        Class::BigInteger => match text.parse::<BigInt>() {
            Ok(number) if !text.contains('_') => heap.big_integer(number),
            _ if text.is_empty() => {
                return Err(Fault::number_format("Zero length BigInteger"));
            }
            // For longer ones, Java only shows the group of digits it read.
            _ if text.len() <= 9 && !text[1..].contains(['+', '-']) => return Err(invalid()),
            _ => return Err(Fault::unsupported("this invalid BigInteger")),
        },
        Class::BigDecimal => match BigDecimal::parse(text) {
            Some(number) => heap.big_decimal(number),
            None => return Err(invalid_decimal(text)),
        },
        _ => return Err(Fault::unsupported("reading this class from text")),
    })
}

fn invalid_decimal(text: &str) -> Box<Fault> {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let first = unsigned.chars().find(|c| !matches!(c, '0'..='9' | '.'));
    match first {
        Some(c) if !matches!(c, 'e' | 'E') && unsigned.matches('.').count() <= 1 => {
            Fault::number_format(format!(
                "Character {c} is neither a decimal digit number, decimal point, nor \"e\" \
                 notation exponential mark."
            ))
        }
        _ => Fault::unsupported("this invalid BigDecimal"),
    }
}

/// Checks what `Double.valueOf` accepts, and removes what Rust does not.
fn floating_point_text(text: &str) -> Result<&str> {
    if text.is_empty() {
        return Err(Fault::number_format("empty String"));
    }
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    if matches!(unsigned, "NaN" | "Infinity") {
        return Ok(text);
    }
    if unsigned.starts_with("0x") || unsigned.starts_with("0X") {
        return Err(Fault::unsupported("hexadecimal floating-point numbers"));
    }
    let digits = text.strip_suffix(['f', 'F', 'd', 'D']).unwrap_or(text);
    let known = |c: char| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-');
    if !digits.contains(|c: char| c.is_ascii_digit()) || !digits.chars().all(known) {
        return Err(Fault::number_format(format!(
            "For input string: \"{text}\""
        )));
    }
    Ok(digits)
}

/// Whether `value` matches `case` in a `switch`.
pub fn is_case(heap: &Heap, case: Value, value: Value) -> bool {
    if case == Value::Null || value == Value::Null {
        return case == value;
    }
    if let Value::Class(class) = case {
        return match value {
            Value::Class(other) => other.extends(class),
            _ => value.class(heap).is_some_and(|from| from.extends(class)),
        };
    }
    if case.is_text(heap) {
        return case.to_text(heap) == value.to_text(heap);
    }
    let is_number = |value: Value| value.class(heap).is_some_and(Class::is_number);
    if is_number(case) {
        return is_number(value) && compare(heap, case, value) == Ok(0);
    }
    case == value
}

/// `value in container`
pub fn is_in(heap: &Heap, value: Value, container: Value) -> bool {
    if value.is_text(heap) && container.is_text(heap) {
        let needle = value.to_text(heap);
        return container.to_text(heap).find(&needle, 0).is_some();
    }
    is_case(heap, container, value)
}

/// What `a.equals(b)` returns. Unlike `==`, this needs equal classes.
pub fn java_equals(heap: &Heap, a: Value, b: Value) -> bool {
    match (a, b) {
        // NaN equals itself here, but 0.0 does not equal -0.0.
        (Value::Float(a), Value::Float(b)) => a.to_bits() == b.to_bits(),
        (Value::Double(a), Value::Double(b)) => a.to_bits() == b.to_bits(),
        (Value::Object(a), Value::Object(b)) => match (heap.get(a), heap.get(b)) {
            (Object::String(a), Object::String(b)) => a == b,
            (Object::GString(_), Object::GString(_)) => {
                Value::Object(a).to_text(heap) == Value::Object(b).to_text(heap)
            }
            (Object::BigInteger(a), Object::BigInteger(b)) => a == b,
            (Object::BigDecimal(a), Object::BigDecimal(b)) => a == b,
            _ => false,
        },
        _ => a == b,
    }
}

/// What `value.hashCode()` returns, or `None` if it is not implemented.
pub fn java_hash(heap: &Heap, value: Value) -> Option<i32> {
    let long = |bits: u64| (bits ^ (bits >> 32)) as i32;
    Some(match value {
        Value::Boolean(true) => 1231,
        Value::Boolean(false) => 1237,
        Value::Character(unit) => unit.into(),
        Value::Byte(n) => n.into(),
        Value::Short(n) => n.into(),
        Value::Integer(n) => n,
        Value::Long(n) => long(n as u64),
        Value::Float(n) if n.is_nan() => 0x7fc0_0000,
        Value::Float(n) => n.to_bits() as i32,
        Value::Double(n) if n.is_nan() => 0x7ff8_0000,
        Value::Double(n) => long(n.to_bits()),
        Value::Null | Value::Class(_) => return None,
        Value::Object(handle) => match heap.get(handle) {
            Object::String(text) => text.java_hash(),
            Object::BigInteger(n) => big_integer_hash(n),
            // The value of a small number, 31 times, plus the scale.
            Object::BigDecimal(n) => {
                let hash = match i64::try_from(n.unscaled()) {
                    Ok(small) => {
                        let magnitude = small.unsigned_abs();
                        let hash = ((magnitude >> 32) as i32)
                            .wrapping_mul(31)
                            .wrapping_add(magnitude as u32 as i32);
                        if small < 0 { hash.wrapping_neg() } else { hash }
                    }
                    Err(_) => big_integer_hash(n.unscaled()),
                };
                hash.wrapping_mul(31).wrapping_add(n.scale())
            }
            Object::GString(_) => return None,
        },
    })
}

fn big_integer_hash(n: &BigInt) -> i32 {
    let digits = n.magnitude().to_u32_digits();
    let hash = digits.iter().rev().fold(0, |hash: i32, &digit| {
        hash.wrapping_mul(31).wrapping_add(digit as i32)
    });
    if n.sign() == num_bigint::Sign::Minus {
        hash.wrapping_neg()
    } else {
        hash
    }
}
