//! The operators of Groovy.

use std::cmp::Ordering;

use num_bigint::BigInt;

use crate::calendar::OldTime;
use crate::convert::to_decimal;
use crate::fault::Allocate;
use crate::format::simple_text;
use crate::{
    BigDecimal, Buffer, Class, Fault, Heap, Host, MAX_LENGTH, Object, Result, Text, TextBuilder,
    Time, Value, class_name, java_equals, java_hash, missing_method, to_java_text, to_text,
    write_to,
};

/// An operator that Groovy turns into a method call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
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
}

impl Operator {
    /// The method that the operator calls.
    pub fn method(self) -> &'static str {
        match self {
            Self::Add => "plus",
            Self::Subtract => "minus",
            Self::Multiply => "multiply",
            Self::Divide => "div",
            Self::Remainder => "remainder",
            Self::Power => "power",
            Self::ShiftLeft => "leftShift",
            Self::ShiftRight => "rightShift",
            Self::ShiftRightUnsigned => "rightShiftUnsigned",
            Self::BitAnd => "and",
            Self::BitOr => "or",
            Self::BitXor => "xor",
        }
    }
}

/// A number in the type that calculations use.
#[derive(Debug, Clone)]
enum Number {
    Integer(i32),
    Long(i64),
    BigInteger(BigInt),
    BigDecimal(BigDecimal),
    Double(f64),
}

impl Number {
    fn of(value: Value, heap: &Heap) -> Option<Self> {
        Some(match value {
            Value::Byte(n) => Self::Integer(n.into()),
            Value::Short(n) => Self::Integer(n.into()),
            Value::Integer(n) => Self::Integer(n),
            Value::Long(n) => Self::Long(n),
            Value::Float(n) => Self::Double(n.into()),
            Value::Double(n) => Self::Double(n),
            Value::Object(handle) => match heap.get(handle) {
                Object::BigInteger(n) => Self::BigInteger(n.clone()),
                Object::BigDecimal(n) => Self::BigDecimal(n.clone()),
                _ => return None,
            },
            _ => return None,
        })
    }

    /// The same, but a character counts as its code.
    fn or_character(value: Value, heap: &Heap) -> Option<Self> {
        match value {
            Value::Character(unit) => Some(Self::Integer(unit.into())),
            _ => Self::of(value, heap),
        }
    }

    fn to_double(&self) -> f64 {
        match self {
            Self::Integer(n) => (*n).into(),
            Self::Long(n) => *n as f64,
            Self::BigInteger(n) => big_to_double(n),
            Self::BigDecimal(n) => n.to_double(),
            Self::Double(n) => *n,
        }
    }

    fn into_decimal(self) -> BigDecimal {
        match self {
            Self::Integer(n) => i64::from(n).into(),
            Self::Long(n) => n.into(),
            Self::BigInteger(n) => n.into(),
            Self::BigDecimal(n) => n,
            Self::Double(_) => unreachable!("doubles are never mixed into decimal math"),
        }
    }

    fn into_big_integer(self) -> BigInt {
        match self {
            Self::Integer(n) => n.into(),
            Self::Long(n) => n.into(),
            Self::BigInteger(n) => n,
            Self::BigDecimal(_) | Self::Double(_) => {
                unreachable!("fractions are never mixed into whole numbers")
            }
        }
    }
}

/// The closest `double`.
pub(crate) fn big_to_double(n: &BigInt) -> f64 {
    BigDecimal::from(n.clone()).to_double()
}

/// Two numbers converted to the type that Groovy calculates in.
enum Pair {
    Integer(i32, i32),
    Long(i64, i64),
    BigInteger(BigInt, BigInt),
    BigDecimal(BigDecimal, BigDecimal),
    Double(f64, f64),
}

fn pair(a: Number, b: Number) -> Pair {
    use Number::{BigDecimal, BigInteger, Double, Integer, Long};
    match (a, b) {
        (Integer(a), Integer(b)) => Pair::Integer(a, b),
        (Integer(a), Long(b)) => Pair::Long(a.into(), b),
        (Long(a), Integer(b)) => Pair::Long(a, b.into()),
        (Long(a), Long(b)) => Pair::Long(a, b),
        (a @ Double(_), b) | (a, b @ Double(_)) => Pair::Double(a.to_double(), b.to_double()),
        (a @ BigDecimal(_), b) | (a, b @ BigDecimal(_)) => {
            Pair::BigDecimal(a.into_decimal(), b.into_decimal())
        }
        (a @ BigInteger(_), b) | (a, b @ BigInteger(_)) => {
            Pair::BigInteger(a.into_big_integer(), b.into_big_integer())
        }
    }
}

/// The result of an operator for two `Integer`, or `None` where that takes more
/// than an instruction or two.
#[inline(always)]
pub fn integer(op: Operator, x: i32, y: i32) -> Option<i32> {
    match op {
        Operator::Add => Some(x.wrapping_add(y)),
        Operator::Subtract => Some(x.wrapping_sub(y)),
        Operator::Multiply => Some(x.wrapping_mul(y)),
        Operator::Remainder if y != 0 => Some(x.wrapping_rem(y)),
        _ => None,
    }
}

/// Like [`integer`] for `Long`, also if one of the two was an `Integer`.
#[inline(always)]
pub fn long(op: Operator, x: i64, y: i64) -> Option<i64> {
    match op {
        Operator::Add => Some(x.wrapping_add(y)),
        Operator::Subtract => Some(x.wrapping_sub(y)),
        Operator::Multiply => Some(x.wrapping_mul(y)),
        _ => None,
    }
}

/// Applies an operator to two values. Collections have methods for it instead.
pub fn binary(host: &mut dyn Host, op: Operator, a: Value, b: Value) -> Result<Value> {
    use Operator::{Add, BitAnd, BitOr, BitXor, Divide, Multiply, Subtract};

    let whole = match (a, b) {
        (Value::Integer(x), Value::Integer(y)) => integer(op, x, y).map(Value::Integer),
        (Value::Long(x), Value::Long(y)) => long(op, x, y).map(Value::Long),
        (Value::Long(x), Value::Integer(y)) => long(op, x, y.into()).map(Value::Long),
        (Value::Integer(x), Value::Long(y)) => long(op, x.into(), y).map(Value::Long),
        _ => None,
    };
    if let Some(value) = whole {
        return Ok(value);
    }
    if a.is_text(host.heap()) {
        return text_operator(host, op, a, b);
    }
    if a == Value::Null {
        if op == Add {
            return null_plus(host, b);
        }
        let method = op.method();
        return Err(Fault::null_pointer(format!(
            "Cannot invoke method {method}() on null object"
        )));
    }
    if let (Value::Boolean(x), Value::Boolean(_) | Value::Null) = (a, b) {
        let y = b == Value::Boolean(true);
        match op {
            BitAnd => return Ok(Value::Boolean(x & y)),
            BitOr => return Ok(Value::Boolean(x | y)),
            BitXor => return Ok(Value::Boolean(x ^ y)),
            _ => {}
        }
    }
    // Characters only take part in the four basic operations.
    let basic = matches!(op, Add | Subtract | Multiply | Divide);
    let number = if basic {
        Number::or_character
    } else {
        Number::of
    };
    let heap = host.heap_mut();
    if op == Operator::Remainder && a.class(heap) == Some(Class::BigDecimal) && is_fraction(b) {
        // Java's own method wins here, which converts the other number.
        let b = crate::cast_argument(host, b, Class::BigDecimal)?;
        return binary(host, op, a, b);
    }
    if let Some(x) = number(a, heap) {
        if let Some(y) = number(b, heap) {
            return arithmetic(heap, op, (a, x), (b, y));
        }
        if op == Add && a.class(heap) != Some(Class::Character) && b.is_text(heap) {
            return concatenate(host, a, b);
        }
        if b == Value::Null {
            return Err(null_operand(heap, op, a));
        }
    }
    Err(missing_method(host, a, op.method(), &[b]))
}

fn null_plus(host: &mut dyn Host, b: Value) -> Result<Value> {
    if b.is_text(host.heap()) {
        return concatenate(host, Value::Null, b);
    }
    let b = to_java_text(host, b)?.to_output();
    Err(Fault::null_pointer(format!("Cannot execute null+{b}")))
}

/// The fault for a number or character with `null` on the right.
fn null_operand(heap: &Heap, op: Operator, a: Value) -> Box<Fault> {
    let class = a.class(heap).map_or("", Class::name);
    let method = op.method();
    let overloads: &[Class] = match op {
        Operator::Add if class != Class::Character.name() => {
            &[Class::Character, Class::String, Class::Number]
        }
        Operator::Add | Operator::Subtract | Operator::Multiply | Operator::Divide => {
            &[Class::Character, Class::Number]
        }
        _ => return Fault::unsupported(format!("null as the argument of {method}()")),
    };
    let mut overloads: Vec<_> = overloads.iter().map(|class| class.name()).collect();
    if op == Operator::Add && class == Class::BigDecimal.name() {
        overloads.push("java.math.MathContext");
    }
    let mut message = format!(
        "Ambiguous method overloading for method {class}#{method}.\nCannot resolve which method \
         to invoke for [null] due to overlapping prototypes between:"
    );
    for overload in overloads {
        message += &format!("\n\t[class {overload}]");
    }
    Fault::exception("groovy.lang.GroovyRuntimeException", message)
}

/// Joins the texts of two values into a `String`.
pub fn concatenate(host: &mut dyn Host, a: Value, b: Value) -> Result<Value> {
    let mut builder = TextBuilder::new();
    write_to(host, a, &mut builder)?;
    write_to(host, b, &mut builder)?;
    Ok(host.string(builder.finish()))
}

fn text_operator(host: &mut dyn Host, op: Operator, a: Value, b: Value) -> Result<Value> {
    let heap = host.heap();
    match op {
        Operator::Add => {
            if a.class(heap) == Some(Class::GStringImpl) && b.is_text(heap) {
                return join_gstrings(host, a, b);
            }
            concatenate(host, a, b)
        }
        Operator::Subtract if matches!(host.object(b), Some(Object::Pattern(_))) => {
            let Some(Object::Pattern(regex)) = host.object(b) else {
                unreachable!("it was a pattern")
            };
            let regex = regex.clone();
            let text = to_text(host, a)?;
            Ok(match regex.find(&text, 0, 0).map(|groups| groups[0]) {
                Some(Some((from, to))) => host.string(cut(&text, from, to)),
                _ => host.string(text),
            })
        }
        Operator::Subtract => {
            let text = to_text(host, a)?;
            let removed = to_text(host, b)?;
            Ok(match text.find(&removed, 0) {
                Some(at) => host.string(cut(&text, at, at + removed.len())),
                None => host.string(text),
            })
        }
        Operator::Multiply => {
            let Some(count) = to_int(heap, b) else {
                return Err(missing_method(host, a, "multiply", &[b]));
            };
            let Ok(count) = usize::try_from(count) else {
                let message = format!(
                    "multiply() should be called with a number of 0 or greater not: {count}"
                );
                return Err(Fault::illegal_argument(message));
            };
            let text = to_text(host, a)?;
            if text.len().saturating_mul(count) > MAX_LENGTH {
                return host.unsupported("strings this long");
            }
            let mut builder = TextBuilder::new();
            if !text.is_empty() {
                (0..count).for_each(|_| builder.push_text(&text));
            }
            Ok(host.string(builder.finish()))
        }
        Operator::ShiftLeft => {
            let mut text = TextBuilder::new();
            write_to(host, a, &mut text)?;
            // Java converts the added value, not Groovy.
            let added = to_java_text(host, b)?;
            text.push_text(&added);
            let class = match a.class(host.heap()) {
                Some(Class::GStringImpl) => Class::StringBuilder,
                _ => Class::StringBuffer,
            };
            Ok(host
                .heap_mut()
                .allocate(Object::Buffer(Buffer { class, text })))
        }
        _ => Err(missing_method(host, a, op.method(), &[b])),
    }
}

/// The text without the units between two indexes.
fn cut(text: &Text, from: usize, to: usize) -> Text {
    let mut builder = TextBuilder::new();
    builder.push_text(&text.slice(0, from));
    builder.push_text(&text.slice(to, text.len()));
    builder.finish()
}

/// `a + b` for a GString and a string or another GString.
fn join_gstrings(host: &mut dyn Host, a: Value, b: Value) -> Result<Value> {
    let (mut texts, mut values) = gstring_parts(host, a)?;
    let (more_texts, more_values) = gstring_parts(host, b)?;
    // The last text of `a` and the first one of `b` become one.
    let mut joint = TextBuilder::new();
    texts.pop().iter().for_each(|text| joint.push_text(text));
    more_texts
        .first()
        .iter()
        .for_each(|text| joint.push_text(text));
    texts.push(joint.finish());
    texts.extend_from_slice(&more_texts[1..]);
    values.extend(more_values);
    Ok(host.heap_mut().gstring(texts.into(), values))
}

/// The texts and values of a GString, or the one text of a String.
fn gstring_parts(host: &mut dyn Host, value: Value) -> Result<(Vec<Text>, Vec<Value>)> {
    if let Some(Object::GString(string)) = host.object(value) {
        return Ok((string.texts.to_vec(), string.values.clone()));
    }
    Ok((vec![to_text(host, value)?], Vec::new()))
}

fn arithmetic(
    heap: &mut Heap,
    op: Operator,
    (a_value, a): (Value, Number),
    (b_value, b): (Value, Number),
) -> Result<Value> {
    use Operator::{
        Add, BitAnd, BitOr, BitXor, Divide, Multiply, Power, Remainder, ShiftLeft, ShiftRight,
        ShiftRightUnsigned, Subtract,
    };

    if matches!(op, ShiftLeft | ShiftRight | ShiftRightUnsigned) {
        return shift(heap, op, (a_value, a), (b_value, b));
    }
    if op == Power {
        // Groovy only has exact methods for the other classes.
        return match a_value {
            Value::Byte(_) | Value::Short(_) => Ok(double_power(&a, &b)),
            _ => power(heap, &a, &b),
        };
    }
    let unsupported = || Err(wrong_number_type(heap, op.method(), a_value));
    Ok(match pair(a, b) {
        Pair::Integer(a, b) => Value::Integer(match op {
            Add => a.wrapping_add(b),
            Subtract => a.wrapping_sub(b),
            Multiply => a.wrapping_mul(b),
            Remainder if b == 0 => return Err(Fault::arithmetic("/ by zero")),
            Remainder => a.wrapping_rem(b),
            BitAnd => a & b,
            BitOr => a | b,
            BitXor => a ^ b,
            _ => return divide(heap, i64::from(a).into(), i64::from(b).into()),
        }),
        Pair::Long(a, b) => Value::Long(match op {
            Add => a.wrapping_add(b),
            Subtract => a.wrapping_sub(b),
            Multiply => a.wrapping_mul(b),
            Remainder if b == 0 => return Err(Fault::arithmetic("/ by zero")),
            Remainder => a.wrapping_rem(b),
            BitAnd => a & b,
            BitOr => a | b,
            BitXor => a ^ b,
            _ => return divide(heap, a.into(), b.into()),
        }),
        Pair::BigInteger(a, b) => match op {
            Add => a + b,
            Subtract => a - b,
            Multiply => a * b,
            Remainder if b == BigInt::ZERO => {
                return Err(Fault::arithmetic("BigInteger divide by zero"));
            }
            Remainder => a % b,
            BitAnd => a & b,
            BitOr => a | b,
            BitXor => a ^ b,
            _ => return divide(heap, a.into(), b.into()),
        }
        .allocate_in(heap),
        Pair::BigDecimal(a, b) => match op {
            Add => a.add(&b)?,
            Subtract => a.subtract(&b)?,
            Multiply => a.multiply(&b)?,
            Remainder => a.remainder(&b)?,
            Divide => return divide(heap, a, b),
            _ => return unsupported(),
        }
        .allocate_in(heap),
        Pair::Double(a, b) => Value::Double(match op {
            Add => a + b,
            Subtract => a - b,
            Multiply => a * b,
            Remainder => a % b,
            Divide => a / b,
            _ => return unsupported(),
        }),
    })
}

fn wrong_number_type(heap: &Heap, method: &str, value: Value) -> Box<Fault> {
    let class = value.class(heap).map_or("null", Class::name);
    let value = simple_text(heap, value);
    Fault::exception(
        "java.lang.UnsupportedOperationException",
        format!("Cannot use {method}() on this number type: {class} with value: {value}"),
    )
}

fn divide(heap: &mut Heap, a: BigDecimal, b: BigDecimal) -> Result<Value> {
    Ok(a.divide(&b)?.allocate_in(heap))
}

/// `a.intdiv(b)`
pub fn integer_divide(host: &mut dyn Host, a: Value, b: Value) -> Result<Value> {
    let heap = host.heap_mut();
    let numbers = Number::or_character(a, heap).zip(Number::or_character(b, heap));
    let Some((x, y)) = numbers else {
        return Err(missing_method(host, a, "intdiv", &[b]));
    };
    Ok(match pair(x, y) {
        Pair::Integer(_, 0) | Pair::Long(_, 0) => return Err(Fault::arithmetic("/ by zero")),
        Pair::Integer(a, b) => Value::Integer(a.wrapping_div(b)),
        Pair::Long(a, b) => Value::Long(a.wrapping_div(b)),
        Pair::BigInteger(_, b) if b == BigInt::ZERO => {
            return Err(Fault::arithmetic("BigInteger divide by zero"));
        }
        Pair::BigInteger(a, b) => heap.big_integer(a / b),
        Pair::BigDecimal(..) | Pair::Double(..) => {
            return Err(wrong_number_type(heap, "intdiv", a));
        }
    })
}

fn shift(
    heap: &mut Heap,
    op: Operator,
    (a_value, a): (Value, Number),
    (b_value, b): (Value, Number),
) -> Result<Value> {
    let distance = match b {
        Number::Integer(n) => n,
        Number::Long(n) => n as i32,
        Number::BigInteger(n) => low_bits(&n) as i32,
        Number::BigDecimal(_) | Number::Double(_) => {
            let class = b_value.class(heap).map_or("null", Class::name);
            let value = simple_text(heap, b_value);
            return Err(Fault::exception(
                "java.lang.UnsupportedOperationException",
                format!(
                    "Shift distance must be an integral type, but {value} ({class}) was supplied"
                ),
            ));
        }
    };
    // Java only looks at the lowest bits of the distance.
    let bits = distance as u32;
    Ok(match (a, op) {
        (Number::Integer(a), Operator::ShiftLeft) => Value::Integer(a.wrapping_shl(bits)),
        (Number::Integer(a), Operator::ShiftRight) => Value::Integer(a.wrapping_shr(bits)),
        (Number::Integer(a), _) => Value::Integer((a as u32).wrapping_shr(bits) as i32),
        (Number::Long(a), Operator::ShiftLeft) => Value::Long(a.wrapping_shl(bits)),
        (Number::Long(a), Operator::ShiftRight) => Value::Long(a.wrapping_shr(bits)),
        (Number::Long(a), _) => Value::Long((a as u64).wrapping_shr(bits) as i64),
        (Number::BigInteger(a), Operator::ShiftLeft | Operator::ShiftRight) => {
            let left = (op == Operator::ShiftLeft) == (distance >= 0);
            let distance = distance.unsigned_abs();
            if left && distance > 100_000_000 {
                return Err(Fault::unsupported("numbers with this many digits"));
            }
            heap.big_integer(if left { a << distance } else { a >> distance })
        }
        _ => return Err(wrong_number_type(heap, op.method(), a_value)),
    })
}

/// The lowest 64 bits in two's complement, which is what Java keeps when it
/// makes a `BigInteger` smaller.
pub(crate) fn low_bits(n: &BigInt) -> i64 {
    let low = n & BigInt::from(u64::MAX);
    u64::try_from(low).map_or(0, |bits| bits as i64)
}

fn power(heap: &mut Heap, a: &Number, b: &Number) -> Result<Value> {
    if let Number::Integer(exponent) = b
        && let Ok(exponent) = u32::try_from(*exponent)
    {
        let base = match a {
            Number::Integer(n) => BigInt::from(*n),
            Number::Long(n) => BigInt::from(*n),
            Number::BigInteger(n) => n.clone(),
            Number::BigDecimal(n) => return Ok(n.pow(exponent)?.allocate_in(heap)),
            Number::Double(_) => return Ok(double_power(a, b)),
        };
        let result = crate::decimal::power(&base, exponent)?;
        return Ok(match a {
            Number::Integer(_) if let Ok(n) = i32::try_from(&result) => Value::Integer(n),
            Number::Long(_) if let Ok(n) = i64::try_from(&result) => Value::Long(n),
            _ => heap.big_integer(result),
        });
    }
    if let (Number::BigInteger(base), Number::Long(_) | Number::BigInteger(_)) = (a, b) {
        let exponent = b.clone().into_big_integer();
        if let Ok(exponent) = i32::try_from(&exponent)
            && let Ok(exponent) = u32::try_from(exponent)
        {
            let result = crate::decimal::power(base, exponent)?;
            return Ok(heap.big_integer(result));
        }
        let result = Value::Double(java_power(a.to_double(), b.to_double()));
        let result = crate::to_number(heap, result, Class::BigDecimal)?;
        return crate::to_number(heap, result, Class::BigInteger);
    }
    Ok(double_power(a, b))
}

/// What `Math.pow` returns.
pub fn java_power(a: f64, b: f64) -> f64 {
    // Unlike in C, 1 to the power of NaN is NaN, and so is (-1) to the power of
    // infinity.
    if b.is_nan() || (a.abs() == 1.0 && b.is_infinite()) {
        f64::NAN
    } else {
        a.powf(b)
    }
}

fn double_power(a: &Number, b: &Number) -> Value {
    let result = java_power(a.to_double(), b.to_double());
    if f64::from(result as i32) == result {
        Value::Integer(result as i32)
    } else if (result as i64) as f64 == result {
        Value::Long(result as i64)
    } else {
        Value::Double(result)
    }
}

/// Whether the operators of a value are methods of `java.time`.
fn is_time(host: &dyn Host, value: Value) -> bool {
    matches!(host.object(value), Some(Object::Time(_)))
}

/// `-value`
pub fn negate(host: &mut dyn Host, value: Value) -> Result<Value> {
    if is_time(host, value) {
        return host.invoke(value, "negative", &[]);
    }
    let heap = host.heap_mut();
    Ok(match value {
        Value::Byte(n) => Value::Byte(n.wrapping_neg()),
        Value::Short(n) => Value::Short(n.wrapping_neg()),
        Value::Integer(n) => Value::Integer(n.wrapping_neg()),
        Value::Long(n) => Value::Long(n.wrapping_neg()),
        Value::Float(n) => Value::Float(-n),
        Value::Double(n) => Value::Double(-n),
        _ => match Number::of(value, heap) {
            Some(Number::BigInteger(n)) => heap.big_integer(-n),
            Some(Number::BigDecimal(n)) => heap.big_decimal(n.negate()),
            _ if matches!(value, Value::Null | Value::Boolean(_)) => {
                return Err(Fault::unsupported("`-` on this value"));
            }
            _ => return Err(missing_method(host, value, "negative", &[])),
        },
    })
}

/// `+value`
pub fn plus_sign(host: &mut dyn Host, value: Value) -> Result<Value> {
    if is_time(host, value) {
        return host.invoke(value, "positive", &[]);
    }
    match Number::of(value, host.heap()) {
        Some(_) => Ok(value),
        None => Err(missing_method(host, value, "positive", &[])),
    }
}

/// `~value`
pub fn bit_not(host: &mut dyn Host, value: Value) -> Result<Value> {
    if value.is_text(host.heap()) {
        let text = to_text(host, value)?;
        let regex = crate::compile(&text)?;
        return Ok(host.heap_mut().allocate(Object::Pattern(regex)));
    }
    let heap = host.heap_mut();
    Ok(match Number::of(value, heap) {
        Some(Number::Integer(n)) => Value::Integer(!n),
        Some(Number::Long(n)) => Value::Long(!n),
        Some(Number::BigInteger(n)) => heap.big_integer(!n),
        Some(_) => return Err(wrong_number_type(heap, "bitwiseNegate", value)),
        None => return Err(missing_method(host, value, "bitwiseNegate", &[])),
    })
}

/// The value after `++`, or before it for `--`.
pub fn step(host: &mut dyn Host, value: Value, increment: bool) -> Result<Value> {
    let method = if increment { "next" } else { "previous" };
    let difference = if increment { 1 } else { -1 };
    match value {
        Value::Null => Err(Fault::null_pointer(format!(
            "Cannot invoke method {method}() on null object"
        ))),
        Value::Integer(n) => Ok(Value::Integer(n.wrapping_add(difference))),
        Value::Character(unit) => Ok(Value::Character(
            unit.wrapping_add_signed(difference as i16),
        )),
        _ if value.is_text(host.heap()) => step_text(host, value, difference as i16),
        _ if value.as_instance(host.heap()).is_some() || is_time(host, value) => {
            host.invoke(value, method, &[])
        }
        _ => match Number::of(value, host.heap()) {
            Some(number) => {
                let one = Number::Integer(1);
                let op = if increment {
                    Operator::Add
                } else {
                    Operator::Subtract
                };
                arithmetic(
                    host.heap_mut(),
                    op,
                    (value, number),
                    (Value::Integer(1), one),
                )
            }
            None => Err(missing_method(host, value, method, &[])),
        },
    }
}

fn step_text(host: &mut dyn Host, value: Value, difference: i16) -> Result<Value> {
    let text = to_text(host, value)?;
    let mut units: Vec<u16> = text.units().collect();
    match units.last_mut() {
        None if difference > 0 => units.push(0),
        None => {
            return Err(Fault::unsupported("`--` on an empty string"));
        }
        // These would carry over to the unit before.
        Some(&mut (0 | u16::MAX)) => return Err(Fault::unsupported("stepping this string")),
        Some(last) => *last = last.wrapping_add_signed(difference),
    }
    Ok(host.string(Text::from_units(units)))
}

/// The value of any number as an `int`, the way Java's `intValue` computes it.
pub fn to_int(heap: &Heap, value: Value) -> Option<i32> {
    Number::of(value, heap).map(|number| match number {
        Number::Double(n) => n as i32,
        _ => to_long_number(number) as i32,
    })
}

/// The value of any number as a `long`, the way Java's `longValue` computes it.
pub fn to_long(heap: &Heap, value: Value) -> Option<i64> {
    Number::of(value, heap).map(to_long_number)
}

fn to_long_number(number: Number) -> i64 {
    match number {
        Number::Integer(n) => n.into(),
        Number::Long(n) => n,
        Number::BigInteger(n) => low_bits(&n),
        // A number too large to expand ends in at least 64 zero bits.
        Number::BigDecimal(n) => n.to_integer().map_or(0, |n| low_bits(&n)),
        Number::Double(n) => n as i64,
    }
}

/// The value of any number as a `double`.
pub fn to_double(heap: &Heap, value: Value) -> Option<f64> {
    Number::of(value, heap).map(|number| number.to_double())
}

/// `a <=> b`, which is -1, 0 or 1. Fails if the values cannot be compared.
pub fn compare(host: &mut dyn Host, a: Value, b: Value) -> Result<i32> {
    if let Some(order) = compare_if_possible(host, a, b)? {
        return Ok(order);
    }
    let mut describe = |value: Value| -> Result<String> {
        let class = class_name(host, value);
        let text = in_message_format(host, value)?;
        Ok(format!("{class} with value '{text}'"))
    };
    let (a, b) = (describe(a)?, describe(b)?);
    Err(Fault::illegal_argument(format!(
        "Cannot compare {a} and {b}"
    )))
}

/// The order that sorting uses. Values that cannot be compared are in the order
/// of their hash codes.
pub fn compare_any(host: &mut dyn Host, a: Value, b: Value) -> Result<i32> {
    if let Some(order) = compare_if_possible(host, a, b)? {
        return Ok(order);
    }
    if a.is_array(host.heap()) || b.is_array(host.heap()) {
        // Their hash codes, and so the order, differ from run to run in Java.
        return host.unsupported("sorting arrays");
    }
    let (x, y) = (java_hash(host, a)?, java_hash(host, b)?);
    if x == y && java_equals(host, a, b)? {
        return Ok(0);
    }
    Ok(if x > y { 1 } else { -1 })
}

/// The text of a value in messages that Java formats.
fn in_message_format(host: &mut dyn Host, value: Value) -> Result<String> {
    let heap = host.heap();
    if let Some(Object::Time(Time::Moment(millis))) = heap.object(value) {
        return Ok(OldTime::new(*millis, &*heap.default_zone()?).short_text());
    }
    if !value.class(heap).is_some_and(Class::is_number) {
        return Ok(to_java_text(host, value)?.to_output());
    }
    if let Some(n) = to_double(heap, value)
        && !n.is_finite()
        && matches!(value, Value::Float(_) | Value::Double(_))
    {
        let sign = if n < 0.0 { "-" } else { "" };
        return Ok(if n.is_nan() {
            "NaN".into()
        } else {
            format!("{sign}∞")
        });
    }
    let wide = match value {
        Value::Float(n) => Value::Double(n.into()),
        _ => value,
    };
    let text = to_decimal(heap, wide)?.to_message_format()?;
    let is_negative_zero = matches!(value, Value::Float(n) if n == 0.0 && n.is_sign_negative())
        || matches!(value, Value::Double(n) if n == 0.0 && n.is_sign_negative());
    Ok(if is_negative_zero { "-0".into() } else { text })
}

/// Whether two values that are no collections are equal, or `None` if that
/// depends on the method `equals` of the first one.
pub(crate) fn equal_simple(host: &mut dyn Host, a: Value, b: Value) -> Result<Option<bool>> {
    let heap = host.heap();
    Ok(Some(match (a, b) {
        (Value::Integer(a), Value::Integer(b)) => a == b,
        (Value::Null, _) | (_, Value::Null) => a == b,
        _ if let (Some(a), Some(b)) = (a.as_string(heap), b.as_string(heap)) => a == b,
        _ if a == b && !is_fraction(a) => true,
        _ if a.is(heap, Class::Comparable) => {
            let (from, to) = (a.class(heap), b.class(heap));
            let related = from
                .zip(to)
                .is_some_and(|(a, b)| a.extends(b) && b != Class::Object);
            (b.is(heap, Class::Comparable) || related)
                && compare_if_possible(host, a, b)? == Some(0)
        }
        _ => return Ok(None),
    }))
}

fn is_fraction(value: Value) -> bool {
    matches!(value, Value::Float(_) | Value::Double(_))
}

fn compare_if_possible(host: &mut dyn Host, a: Value, b: Value) -> Result<Option<i32>> {
    let sign = |ordering: Ordering| Ok(Some(ordering as i32));
    match (a, b) {
        (Value::Null, Value::Null) => return Ok(Some(0)),
        (Value::Null, _) => return Ok(Some(-1)),
        (_, Value::Null) => return Ok(Some(1)),
        (Value::Boolean(a), Value::Boolean(b)) => return sign(a.cmp(&b)),
        (Value::Integer(a), Value::Integer(b)) => return sign(a.cmp(&b)),
        (Value::Class(a), Value::Class(b)) if a == b => return Ok(Some(0)),
        (Value::Object(_), Value::Object(_)) if a == b => return Ok(Some(0)),
        _ => {}
    }
    if a.is(host.heap(), Class::Comparable) && a.as_instance(host.heap()).is_some() {
        // Groovy calls `compareTo(Object)`, which fails for other classes.
        let order = match host.invoke(a, "compareTo", &[b]) {
            Err(fault) if is_missing_compare_to(&fault) => return Ok(None),
            order => order?,
        };
        return match order {
            Value::Integer(order) => Ok(Some(order.signum())),
            _ => host.unsupported("this result of `compareTo`"),
        };
    }
    if let (Some(Object::Time(x)), Some(Object::Time(y))) = (host.object(a), host.object(b)) {
        return Ok(x.compare(y).map(i32::signum));
    }
    if let (Some(Object::File(x)), Some(Object::File(y))) = (host.object(a), host.object(b)) {
        return Ok(Some(
            Text::from(&**x).java_compare(&Text::from(&**y)).signum(),
        ));
    }
    let text = |host: &mut dyn Host, value: Value| {
        if value.is_text(host.heap()) {
            to_text(host, value).map(Some)
        } else {
            Ok(None)
        }
    };
    let a_text = text(host, a)?;
    let b_text = text(host, b)?;
    // A string with one character compares to numbers like that character.
    let code = |text: &Text| (text.len() == 1).then(|| Number::Integer(text.unit(0).into()));
    match (&a_text, &b_text) {
        (Some(a), Some(b)) => return Ok(Some(a.java_compare(b).signum())),
        (Some(text), None) => {
            if let Value::Character(unit) = b {
                let order = text.java_compare(&Text::from_units([unit]));
                return Ok(Some(order.signum()));
            }
            if let Some(b) = Number::of(b, host.heap())
                && let Some(a) = code(text)
            {
                return sign(compare_numbers(a, b));
            }
            // GStrings compare themselves with the text of anything.
            if a.class(host.heap()) == Some(Class::GStringImpl) {
                let order = text.java_compare(&to_text(host, b)?);
                return Ok(Some(order.signum()));
            }
            return Ok(None);
        }
        (None, Some(text)) => {
            if let Value::Character(unit) = a {
                let order = Text::from_units([unit]).java_compare(text);
                return Ok(Some(order.signum()));
            }
            let numbers = Number::of(a, host.heap()).zip(code(text));
            return Ok(numbers.map(|(a, b)| compare_numbers(a, b) as i32));
        }
        (None, None) => {}
    }
    if let (Value::Character(a), Value::Character(b)) = (a, b) {
        return sign(a.cmp(&b));
    }
    if let (Some(Object::Buffer(a)), Some(Object::Buffer(b))) = (host.object(a), host.object(b))
        && a.class == b.class
    {
        let (a, b) = (a.text.clone().finish(), b.text.clone().finish());
        return Ok(Some(a.java_compare(&b).signum()));
    }
    let heap = host.heap();
    let numbers = Number::or_character(a, heap).zip(Number::or_character(b, heap));
    Ok(numbers.map(|(a, b)| compare_numbers(a, b) as i32))
}

fn compare_numbers(a: Number, b: Number) -> Ordering {
    match pair(a, b) {
        Pair::Integer(a, b) => a.cmp(&b),
        Pair::Long(a, b) => a.cmp(&b),
        Pair::BigInteger(a, b) => a.cmp(&b),
        Pair::BigDecimal(a, b) => a.compare(&b),
        // Like `Double.compare`: -0.0 is less than 0.0, and NaN is equal to
        // itself and greater than anything else.
        Pair::Double(a, b) => a
            .partial_cmp(&b)
            .filter(|ordering| *ordering != Ordering::Equal)
            .unwrap_or_else(|| match (a.is_nan(), b.is_nan()) {
                (false, false) => b.is_sign_negative().cmp(&a.is_sign_negative()),
                (a, b) => a.cmp(&b),
            }),
    }
}

/// Whether `compareTo` does not accept the argument, unlike a failure inside of
/// it, which has a place already.
fn is_missing_compare_to(fault: &Fault) -> bool {
    matches!(
        fault,
        Fault::Exception {
            class: "groovy.lang.MissingMethodException",
            message: Some(message),
        } if message.starts_with("No signature of method: compareTo ")
    )
}
