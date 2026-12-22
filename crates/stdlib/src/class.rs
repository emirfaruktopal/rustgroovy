use rustgroovy_runtime::{
    Choice, Class, Fault, Host, Object, Result, Value, choose, compare, items_of, java_equals,
    java_power, parse_number, to_java_text, to_text,
};

use crate::cast_all;
use crate::number::{absolute, round_double, round_float};

/// `Class.name`
pub(crate) fn static_property(host: &mut dyn Host, class: Class, name: &str) -> Result<Value> {
    Ok(match (class, name) {
        (_, "name") => host.string(class.name()),
        (_, "simpleName") => host.string(class.simple_name()),
        (Class::Byte, "MAX_VALUE") => Value::Byte(i8::MAX),
        (Class::Byte, "MIN_VALUE") => Value::Byte(i8::MIN),
        (Class::Short, "MAX_VALUE") => Value::Short(i16::MAX),
        (Class::Short, "MIN_VALUE") => Value::Short(i16::MIN),
        (Class::Integer, "MAX_VALUE") => Value::Integer(i32::MAX),
        (Class::Integer, "MIN_VALUE") => Value::Integer(i32::MIN),
        (Class::Long, "MAX_VALUE") => Value::Long(i64::MAX),
        (Class::Long, "MIN_VALUE") => Value::Long(i64::MIN),
        (Class::Float, "MAX_VALUE") => Value::Float(f32::MAX),
        (Class::Float, "MIN_VALUE") => Value::Float(f32::from_bits(1)),
        (Class::Float, "NaN") => Value::Float(f32::NAN),
        (Class::Float, "POSITIVE_INFINITY") => Value::Float(f32::INFINITY),
        (Class::Float, "NEGATIVE_INFINITY") => Value::Float(f32::NEG_INFINITY),
        (Class::Double, "MAX_VALUE") => Value::Double(f64::MAX),
        (Class::Double, "MIN_VALUE") => Value::Double(f64::from_bits(1)),
        (Class::Double, "NaN") => Value::Double(f64::NAN),
        (Class::Double, "POSITIVE_INFINITY") => Value::Double(f64::INFINITY),
        (Class::Double, "NEGATIVE_INFINITY") => Value::Double(f64::NEG_INFINITY),
        (Class::Boolean, "TRUE") => Value::Boolean(true),
        (Class::Boolean, "FALSE") => Value::Boolean(false),
        (Class::BigInteger | Class::BigDecimal, "ZERO" | "ONE" | "TWO" | "TEN") => {
            let n: i64 = match name {
                "ZERO" => 0,
                "ONE" => 1,
                "TWO" => 2,
                _ => 10,
            };
            if class == Class::BigInteger {
                host.heap_mut().big_integer(n.into())
            } else {
                host.heap_mut().big_decimal(n.into())
            }
        }
        (Class::Closure, "OWNER_FIRST") => Value::Integer(0),
        (Class::Closure, "DELEGATE_FIRST") => Value::Integer(1),
        (Class::Closure, "OWNER_ONLY") => Value::Integer(2),
        (Class::Closure, "DELEGATE_ONLY") => Value::Integer(3),
        (Class::Closure, "TO_SELF") => Value::Integer(4),
        (Class::Math, "PI") => Value::Double(std::f64::consts::PI),
        (Class::Math, "E") => Value::Double(std::f64::consts::E),
        _ => {
            if class.is_time()
                && let Some(value) = crate::time::static_property(host, class, name)
            {
                return Ok(value);
            }
            let class = class.simple_name();
            return Err(Fault::unsupported(format!("the property {class}.{name}")));
        }
    })
}

/// `Class.name(args)`
pub(crate) fn call_static(
    host: &mut dyn Host,
    class: Class,
    name: &str,
    args: &[Value],
) -> Result<Value> {
    let result = match (name, args) {
        ("getName", []) => Some(host.string(class.name())),
        ("getSimpleName", []) => Some(host.string(class.simple_name())),
        ("toString", []) => {
            let text = to_text(host, Value::Class(class))?;
            Some(host.string(text))
        }
        ("getClass", []) => Some(Value::Class(Class::Class)),
        ("equals", [other]) => {
            let equal = java_equals(host, Value::Class(class), *other)?;
            Some(Value::Boolean(equal))
        }
        ("isInstance", [value]) => {
            let from = value.class(host.heap());
            Some(Value::Boolean(from.is_some_and(|from| from.extends(class))))
        }
        ("isCase", [value]) => {
            let found = rustgroovy_runtime::is_case(host, Value::Class(class), *value)?;
            Some(Value::Boolean(found))
        }
        ("format", [format, args @ ..])
            if class == Class::String && format.is_text(host.heap()) =>
        {
            let format = to_text(host, *format)?.to_output();
            let args = match *args {
                [array] if matches!(host.heap().object(array), Some(Object::Array(_))) => {
                    items_of(host, array)?
                }
                _ => args.to_vec(),
            };
            let text = crate::printf::java_format(host, &format, &args)?;
            Some(host.string(text))
        }
        ("valueOf", [value]) if class == Class::String => {
            let text = to_java_text(host, *value)?;
            Some(host.string(text))
        }
        ("join", [separator, items])
            if class == Class::String
                && separator.is_text(host.heap())
                && items.is(host.heap(), Class::Iterable) =>
        {
            Some(host.invoke(*items, "join", &[*separator])?)
        }
        ("compile", [text]) if class == Class::Pattern && text.is_text(host.heap()) => {
            Some(crate::pattern::new_pattern(host, *text)?)
        }
        ("matches", [regex, text])
            if class == Class::Pattern
                && regex.is_text(host.heap())
                && text.is_text(host.heap()) =>
        {
            Some(Value::Boolean(crate::pattern::matches(
                host, *text, *regex,
            )?))
        }
        _ if class == Class::Math => call_math(host, name, args)?,
        _ if class == Class::JsonOutput => crate::json::call_output(host, name, args)?,
        _ if class.is_time() => crate::time::call_static(host, class, name, args)?,
        _ if class.is_number() => call_on_number_class(host, class, name, args)?,
        _ => None,
    };
    result.ok_or_else(|| {
        let class = class.simple_name();
        Fault::unsupported(format!("the method {class}.{name}()"))
    })
}

fn call_on_number_class(
    host: &mut dyn Host,
    class: Class,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let same_class = args.iter().all(|arg| arg.class(host.heap()) == Some(class));
    Ok(Some(match (name, args) {
        ("parseInt" | "valueOf", [text]) | ("parseLong" | "valueOf", [text])
            if text.is_text(host.heap())
                && matches!(
                    (class, name),
                    (Class::Integer, "parseInt" | "valueOf")
                        | (Class::Long, "parseLong" | "valueOf")
                ) =>
        {
            let text = to_text(host, *text)?;
            // Unlike `toInteger`, these do not accept spaces.
            if text.units().any(|unit| unit <= 0x20) {
                let message = format!("For input string: \"{}\"", text.to_output());
                return Err(Fault::number_format(message));
            }
            parse_number(host.heap_mut(), &text, class)?
        }
        ("parseDouble" | "valueOf", [text])
            if class == Class::Double && text.is_text(host.heap()) =>
        {
            let text = to_text(host, *text)?;
            parse_number(host.heap_mut(), &text, class)?
        }
        ("valueOf", [value]) if same_class => *value,
        ("compare", [a, b]) if same_class => Value::Integer(compare(host, *a, *b)?),
        ("toString", [value]) if same_class => {
            let text = to_text(host, *value)?;
            host.string(text)
        }
        ("toBinaryString", [Value::Integer(n)]) if class == Class::Integer => {
            host.string(format!("{n:b}"))
        }
        ("toHexString", [Value::Integer(n)]) if class == Class::Integer => {
            host.string(format!("{n:x}"))
        }
        ("toOctalString", [Value::Integer(n)]) if class == Class::Integer => {
            host.string(format!("{n:o}"))
        }
        ("isNaN", [Value::Double(n)]) if class == Class::Double => Value::Boolean(n.is_nan()),
        _ => return Ok(None),
    }))
}

fn call_math(host: &mut dyn Host, name: &str, args: &[Value]) -> Result<Option<Value>> {
    use Class::{PrimitiveDouble, PrimitiveFloat, PrimitiveInt, PrimitiveLong};

    const ONE: [&[Class]; 4] = [
        &[PrimitiveInt],
        &[PrimitiveLong],
        &[PrimitiveFloat],
        &[PrimitiveDouble],
    ];
    const TWO: [&[Class]; 4] = [
        &[PrimitiveInt, PrimitiveInt],
        &[PrimitiveLong, PrimitiveLong],
        &[PrimitiveFloat, PrimitiveFloat],
        &[PrimitiveDouble, PrimitiveDouble],
    ];
    let overloads: &[&[Class]] = match name {
        "abs" => &ONE,
        "round" => &ONE[2..],
        "max" | "min" => &TWO,
        "sqrt" | "floor" | "ceil" => &ONE[3..],
        "pow" => &TWO[3..],
        _ => return Ok(None),
    };
    let classes: Vec<_> = args.iter().map(|arg| arg.class(host.heap())).collect();
    let Choice::Method(index) = choose(overloads, &classes) else {
        return Ok(None);
    };
    let args = cast_all(host, args, overloads[index][0])?;
    Ok(Some(match (name, &args[..]) {
        ("abs", [n]) => absolute(host, *n)?,
        ("round", [Value::Float(n)]) => round_float(*n),
        ("round", [Value::Double(n)]) => round_double(*n),
        ("sqrt", [Value::Double(n)]) => Value::Double(n.sqrt()),
        ("floor", [Value::Double(n)]) => Value::Double(n.floor()),
        ("ceil", [Value::Double(n)]) => Value::Double(n.ceil()),
        ("pow", [Value::Double(a), Value::Double(b)]) => Value::Double(java_power(*a, *b)),
        ("max" | "min", [a, b]) => {
            let is_nan = |value: Value| match value {
                Value::Float(n) => n.is_nan(),
                Value::Double(n) => n.is_nan(),
                _ => false,
            };
            // NaN is greater than anything else when comparing.
            let keep_first = if is_nan(*a) || is_nan(*b) {
                is_nan(*a)
            } else {
                (compare(host, *a, *b)? > 0) == (name == "max")
            };
            if keep_first { *a } else { *b }
        }
        _ => return Ok(None),
    }))
}
