use rustgroovy_runtime::{
    Class, Fault, Heap, Object, Result, Value, integer_divide, negate, to_number, widen_float,
};

/// Calls a method on a number, or returns `None` if it is not implemented.
pub(crate) fn call(
    heap: &mut Heap,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let Some(class) = receiver.class(heap) else {
        return Ok(None);
    };
    let is_decimal = class == Class::BigDecimal;
    let target = match name {
        "byteValue" => Some(Class::Byte),
        "shortValue" => Some(Class::Short),
        "intValue" | "toInteger" => Some(Class::Integer),
        "longValue" | "toLong" => Some(Class::Long),
        "floatValue" | "toFloat" => Some(Class::Float),
        "doubleValue" | "toDouble" => Some(Class::Double),
        "toBigInteger" => Some(Class::BigInteger),
        "toBigDecimal" => Some(Class::BigDecimal),
        _ => None,
    };
    if name == "toDouble" && args.is_empty() {
        return to_number(heap, widen_float(receiver), Class::Double).map(Some);
    }
    if let (Some(target), []) = (target, args) {
        return to_number(heap, receiver, target).map(Some);
    }
    Ok(Some(match (name, args) {
        ("abs", []) => absolute(heap, receiver)?,
        ("negate", []) if matches!(receiver, Value::Object(_)) => negate(heap, receiver)?,
        ("intdiv", [other]) => integer_divide(heap, receiver, *other)?,
        ("isNaN", []) if let Some(n) = floating_point(receiver) => Value::Boolean(n.is_nan()),
        ("isInfinite", []) if let Some(n) = floating_point(receiver) => {
            Value::Boolean(n.is_infinite())
        }
        ("round", []) => match receiver {
            Value::Float(n) => round_float(n),
            Value::Double(n) => round_double(n),
            _ => return round_decimal(heap, receiver, 0),
        },
        ("round", [Value::Integer(scale)]) if is_decimal => {
            return round_decimal(heap, receiver, *scale);
        }
        ("round", [Value::Integer(scale)]) => match receiver {
            Value::Double(n) => Value::Double(round_to_scale(n, *scale)),
            Value::Float(n) => Value::Float(round_to_scale(n.into(), *scale) as f32),
            _ => return Ok(None),
        },
        ("setScale", [Value::Integer(scale)]) if let Some(n) = decimal(heap, receiver) => {
            let rounded = n.round_to_scale(*scale)?;
            if rounded.compare(&n).is_ne() {
                return Err(Fault::exception(
                    "java.lang.ArithmeticException",
                    "Rounding necessary",
                ));
            }
            heap.big_decimal(rounded)
        }
        ("scale", []) if let Some(n) = decimal(heap, receiver) => Value::Integer(n.scale()),
        ("precision", []) if let Some(n) = decimal(heap, receiver) => {
            Value::Integer(n.precision() as i32)
        }
        ("stripTrailingZeros", []) if let Some(n) = decimal(heap, receiver) => {
            heap.big_decimal(n.strip_trailing_zeros())
        }
        ("toPlainString", []) if let Some(n) = decimal(heap, receiver) => {
            let text = n.to_plain_string()?;
            heap.string(text.as_str())
        }
        ("unscaledValue", []) if let Some(n) = decimal(heap, receiver) => {
            heap.big_integer(n.unscaled().clone())
        }
        ("signum", []) if let Some(n) = decimal(heap, receiver) => Value::Integer(n.signum()),
        _ => return Ok(None),
    }))
}

fn decimal(heap: &Heap, value: Value) -> Option<rustgroovy_runtime::BigDecimal> {
    match value {
        Value::Object(handle) => match heap.get(handle) {
            Object::BigDecimal(n) => Some(n.clone()),
            _ => None,
        },
        _ => None,
    }
}

fn floating_point(value: Value) -> Option<f64> {
    match value {
        Value::Float(n) => Some(n.into()),
        Value::Double(n) => Some(n),
        _ => None,
    }
}

pub(crate) fn absolute(heap: &mut Heap, value: Value) -> Result<Value> {
    Ok(match value {
        Value::Byte(n) => Value::Integer(i32::from(n).abs()),
        Value::Short(n) => Value::Integer(i32::from(n).abs()),
        Value::Integer(n) => Value::Integer(n.wrapping_abs()),
        Value::Long(n) => Value::Long(n.wrapping_abs()),
        Value::Float(n) => Value::Float(n.abs()),
        Value::Double(n) => Value::Double(n.abs()),
        Value::Object(handle) => {
            let negative = match heap.get(handle) {
                Object::BigInteger(n) => n.sign() == num_bigint::Sign::Minus,
                Object::BigDecimal(n) => n.signum() < 0,
                _ => false,
            };
            if negative {
                negate(heap, value)?
            } else {
                value
            }
        }
        _ => value,
    })
}

/// Java's `Math.round`, which rounds halves up.
pub(crate) fn round_double(n: f64) -> Value {
    Value::Long(half_up(n) as i64)
}

/// Java's `Math.round`, which rounds halves up.
pub(crate) fn round_float(n: f32) -> Value {
    Value::Integer(half_up(n.into()) as i32)
}

fn half_up(n: f64) -> f64 {
    let floor = n.floor();
    // Adding 0.5 first could round up a number just below a half.
    if n - floor >= 0.5 { floor + 1.0 } else { floor }
}

fn round_to_scale(n: f64, scale: i32) -> f64 {
    let factor = 10f64.powf(scale.into());
    (n * factor + 0.5).floor() / factor
}

fn round_decimal(heap: &mut Heap, value: Value, scale: i32) -> Result<Option<Value>> {
    let Some(n) = decimal(heap, value) else {
        return Ok(None);
    };
    let rounded = n.round_to_scale(scale)?;
    Ok(Some(heap.big_decimal(rounded)))
}
