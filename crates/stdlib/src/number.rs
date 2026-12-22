use rustgroovy_runtime::{
    Class, Fault, Host, Object, Operator, ROUNDING_MODES, Result, Time, Value, binary, compare,
    integer_divide, negate, parse_number, to_double, to_int, to_long, to_number, to_text,
    widen_float,
};

use crate::callback::is_closure;

/// Calls a method on a number, or returns `None` if it is not implemented.
pub(crate) fn call(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let Some(class) = receiver.class(host.heap()) else {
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
        return to_number(host.heap_mut(), widen_float(receiver), Class::Double).map(Some);
    }
    if let (Some(target), []) = (target, args) {
        return to_number(host.heap_mut(), receiver, target).map(Some);
    }
    Ok(Some(match (name, args) {
        ("abs", []) => absolute(host, receiver)?,
        ("negate", []) if matches!(receiver, Value::Object(_)) => negate(host, receiver)?,
        ("intdiv", [other]) => integer_divide(host, receiver, *other)?,
        ("isNaN", []) if let Some(n) = floating_point(receiver) => Value::Boolean(n.is_nan()),
        ("isInfinite", []) if let Some(n) = floating_point(receiver) => {
            Value::Boolean(n.is_infinite())
        }
        ("round", []) => match receiver {
            Value::Float(n) => round_float(n),
            Value::Double(n) => round_double(n),
            _ => return round_decimal(host, receiver, 0),
        },
        ("round", [Value::Integer(scale)]) if is_decimal => {
            return round_decimal(host, receiver, *scale);
        }
        ("round", [Value::Integer(scale)]) => match receiver {
            Value::Double(n) => Value::Double(round_to_scale(n, *scale)),
            Value::Float(n) => Value::Float(round_to_scale(n.into(), *scale) as f32),
            _ => return Ok(None),
        },
        ("setScale", [Value::Integer(scale)]) if let Some(n) = decimal(host, receiver) => {
            let rounded = n.with_scale(*scale, "UNNECESSARY")?;
            host.heap_mut().big_decimal(rounded)
        }
        ("setScale", [Value::Integer(scale), mode])
            if let Some(n) = decimal(host, receiver)
                && let Some(mode) = rounding_mode(host, *mode)? =>
        {
            let rounded = n.with_scale(*scale, mode)?;
            host.heap_mut().big_decimal(rounded)
        }
        ("divide", [other, rest @ ..])
            if let Some(n) = decimal(host, receiver)
                && let Some(other) = decimal_argument(host, *other)? =>
        {
            let (scale, mode) = match *rest {
                [] => {
                    let Some(quotient) = n.divide_exactly(&other)? else {
                        return Err(Fault::exception(
                            "java.lang.ArithmeticException",
                            "Non-terminating decimal expansion; no exact representable \
                             decimal result.",
                        ));
                    };
                    return Ok(Some(host.heap_mut().big_decimal(quotient)));
                }
                [mode] => (n.scale(), mode),
                [Value::Integer(scale), mode] => (scale, mode),
                _ => return Ok(None),
            };
            let Some(mode) = rounding_mode(host, mode)? else {
                return Ok(None);
            };
            if other.signum() == 0 {
                // The message depends on how Java stores the numbers.
                return host.unsupported("dividing by zero with a rounding mode");
            }
            let quotient = n.divide_to_scale(&other, scale, mode)?;
            host.heap_mut().big_decimal(quotient)
        }
        ("scale", []) if let Some(n) = decimal(host, receiver) => Value::Integer(n.scale()),
        ("precision", []) if let Some(n) = decimal(host, receiver) => {
            Value::Integer(n.precision() as i32)
        }
        ("stripTrailingZeros", []) if let Some(n) = decimal(host, receiver) => {
            host.heap_mut().big_decimal(n.strip_trailing_zeros())
        }
        ("toPlainString", []) if let Some(n) = decimal(host, receiver) => {
            let text = n.to_plain_string()?;
            host.string(text.as_str())
        }
        ("unscaledValue", []) if let Some(n) = decimal(host, receiver) => {
            host.heap_mut().big_integer(n.unscaled().clone())
        }
        ("signum", []) if let Some(n) = decimal(host, receiver) => Value::Integer(n.signum()),
        ("times", [closure]) if is_closure(host, *closure) => {
            let count = to_int(host.heap(), receiver).unwrap_or(0);
            let kept = host.kept();
            for n in 0..count {
                host.call(*closure, &[Value::Integer(n)])?;
                host.release(kept);
            }
            Value::Null
        }
        ("upto" | "downto", [to, closure])
            if is_closure(host, *closure) && to.is(host.heap(), Class::Number) =>
        {
            count_to(host, receiver, *to, *closure, name == "upto")?
        }
        ("step", [to, step, closure])
            if is_closure(host, *closure)
                && to.is(host.heap(), Class::Number)
                && step.is(host.heap(), Class::Number) =>
        {
            count_in_steps(host, receiver, *to, *step, *closure)?
        }
        _ => return Ok(None),
    }))
}

/// `from.upto(to) { ... }` and `from.downto(to) { ... }`
fn count_to(
    host: &mut dyn Host,
    from: Value,
    to: Value,
    closure: Value,
    up: bool,
) -> Result<Value> {
    let heap = host.heap();
    let (start, end, one) = match from {
        Value::Long(_) => (
            from,
            Value::Long(to_long(heap, to).unwrap_or(0)),
            Value::Long(1),
        ),
        Value::Double(_) => {
            let to = to_double(heap, to).unwrap_or(0.0);
            (from, Value::Double(to), Value::Double(1.0))
        }
        Value::Float(_) => return host.unsupported("counting with floats"),
        Value::Object(_) => {
            let class = from.class(heap).unwrap_or(Class::Number);
            if class == Class::BigInteger && !matches!(to, Value::Integer(_) | Value::Long(_)) {
                return host.unsupported("counting between these numbers");
            }
            let one = match class {
                Class::BigInteger => host.heap_mut().big_integer(1.into()),
                _ => parse_number(host.heap_mut(), &"1.0".into(), Class::BigDecimal)?,
            };
            (from, to, one)
        }
        _ => {
            let from = Value::Integer(to_int(heap, from).unwrap_or(0));
            let to = Value::Integer(to_int(heap, to).unwrap_or(0));
            (from, to, Value::Integer(1))
        }
    };
    host.keep(one);
    let order = compare(host, start, end)?;
    if (up && order > 0) || (!up && order < 0) {
        if matches!(from, Value::Object(_)) {
            return host.unsupported("counting in the wrong direction with these numbers");
        }
        let (name, less) = if up {
            ("upto", "less")
        } else {
            ("downto", "greater")
        };
        let (to, from) = (to_text(host, to)?, to_text(host, from)?);
        let (to, from) = (to.to_output(), from.to_output());
        return Err(Fault::exception(
            "groovy.lang.GroovyRuntimeException",
            format!(
                "The argument ({to}) to {name}() cannot be {less} than the value ({from}) it's \
                 called on."
            ),
        ));
    }
    let op = if up {
        Operator::Add
    } else {
        Operator::Subtract
    };
    let kept = host.kept();
    let mut current = start;
    loop {
        host.keep(current);
        host.call(closure, &[current])?;
        let next = binary(host, op, current, one)?;
        // Integers would wrap around after the largest one.
        let order = compare(host, next, current)?;
        if (up && order <= 0) || (!up && order >= 0) {
            return host.unsupported("counting to the largest number");
        }
        let order = compare(host, next, end)?;
        if (up && order > 0) || (!up && order < 0) {
            return Ok(Value::Null);
        }
        host.release(kept);
        current = next;
    }
}

/// `from.step(to, step) { ... }`
fn count_in_steps(
    host: &mut dyn Host,
    from: Value,
    to: Value,
    step: Value,
    closure: Value,
) -> Result<Value> {
    let heap = host.heap();
    let any = |class: Class| [from, to, step].iter().any(|n| n.is(heap, class));
    let class = if any(Class::BigDecimal) {
        Class::BigDecimal
    } else if any(Class::BigInteger) {
        Class::BigInteger
    } else {
        Class::Integer
    };
    let mut numbers = [from, to, step];
    for number in &mut numbers {
        *number = to_number(host.heap_mut(), *number, class)?;
        host.keep(*number);
    }
    let [mut current, to, step] = numbers;
    let direction = compare(host, step, Value::Integer(0))?;
    let distance = compare(host, to, current)?;
    if distance == 0 {
        return Ok(Value::Null);
    }
    if direction != distance {
        let mut shown = Vec::new();
        for number in [current, to, step] {
            shown.push(to_text(host, number)?.to_output());
        }
        return Err(Fault::exception(
            "groovy.lang.GroovyRuntimeException",
            format!(
                "Infinite loop in {}.step({}, {})",
                shown[0], shown[1], shown[2]
            ),
        ));
    }
    let kept = host.kept();
    while compare(host, to, current)? == direction {
        host.keep(current);
        host.call(closure, &[current])?;
        let next = binary(host, Operator::Add, current, step)?;
        if compare(host, next, current)? != direction {
            return host.unsupported("counting to the largest number");
        }
        host.release(kept);
        current = next;
    }
    Ok(Value::Null)
}

/// The name of a `RoundingMode` or of a number such as `BigDecimal.ROUND_UP`.
fn rounding_mode(host: &dyn Host, mode: Value) -> Result<Option<&'static str>> {
    let place = match (mode, host.object(mode)) {
        (Value::Integer(place), _) => usize::try_from(place).unwrap_or(usize::MAX),
        (_, Some(Object::Time(Time::Rounding(place)))) => usize::from(*place),
        _ => return Ok(None),
    };
    match ROUNDING_MODES.get(place) {
        Some(mode) => Ok(Some(mode)),
        None => Err(Fault::illegal_argument("Invalid rounding mode")),
    }
}

/// An argument for a parameter of the type `BigDecimal`.
fn decimal_argument(
    host: &mut dyn Host,
    value: Value,
) -> Result<Option<rustgroovy_runtime::BigDecimal>> {
    if !matches!(
        value.class(host.heap()),
        Some(Class::Integer | Class::Long | Class::BigInteger | Class::BigDecimal)
    ) {
        return Ok(None);
    }
    let value = to_number(host.heap_mut(), value, Class::BigDecimal)?;
    Ok(decimal(host, value))
}

fn decimal(host: &dyn Host, value: Value) -> Option<rustgroovy_runtime::BigDecimal> {
    match value {
        Value::Object(handle) => match host.heap().get(handle) {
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

pub(crate) fn absolute(host: &mut dyn Host, value: Value) -> Result<Value> {
    Ok(match value {
        Value::Byte(n) => Value::Integer(i32::from(n).abs()),
        Value::Short(n) => Value::Integer(i32::from(n).abs()),
        Value::Integer(n) => Value::Integer(n.wrapping_abs()),
        Value::Long(n) => Value::Long(n.wrapping_abs()),
        Value::Float(n) => Value::Float(n.abs()),
        Value::Double(n) => Value::Double(n.abs()),
        Value::Object(handle) => {
            let negative = match host.heap().get(handle) {
                Object::BigInteger(n) => n.sign() == num_bigint::Sign::Minus,
                Object::BigDecimal(n) => n.signum() < 0,
                _ => false,
            };
            if negative {
                negate(host, value)?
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

fn round_decimal(host: &mut dyn Host, value: Value, scale: i32) -> Result<Option<Value>> {
    let Some(n) = decimal(host, value) else {
        return Ok(None);
    };
    let rounded = n.round_to_scale(scale)?;
    Ok(Some(host.heap_mut().big_decimal(rounded)))
}
