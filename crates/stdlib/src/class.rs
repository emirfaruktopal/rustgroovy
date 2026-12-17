use rustgroovy_runtime::{
    Choice, Class, Fault, Heap, Result, Value, choose, compare, java_equals, java_power,
    parse_number,
};

use crate::cast_all;
use crate::number::{absolute, round_double, round_float};

/// `Class.name`
pub(crate) fn static_property(heap: &mut Heap, class: Class, name: &str) -> Result<Value> {
    Ok(match (class, name) {
        (_, "name") => heap.string(class.name()),
        (_, "simpleName") => heap.string(class.simple_name()),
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
                heap.big_integer(n.into())
            } else {
                heap.big_decimal(n.into())
            }
        }
        (Class::Math, "PI") => Value::Double(std::f64::consts::PI),
        (Class::Math, "E") => Value::Double(std::f64::consts::E),
        _ => {
            let class = class.simple_name();
            return Err(Fault::unsupported(format!("the property {class}.{name}")));
        }
    })
}

/// `Class.name(args)`
pub(crate) fn call_static(
    heap: &mut Heap,
    class: Class,
    name: &str,
    args: &[Value],
) -> Result<Value> {
    let result = match (name, args) {
        ("getName", []) => Some(heap.string(class.name())),
        ("getSimpleName", []) => Some(heap.string(class.simple_name())),
        ("toString", []) => {
            let text = Value::Class(class).to_text(heap);
            Some(heap.string(text))
        }
        ("getClass", []) => Some(Value::Class(Class::Class)),
        ("equals", [other]) => {
            let equal = java_equals(heap, Value::Class(class), *other);
            Some(Value::Boolean(equal))
        }
        ("isInstance", [value]) => {
            let from = value.class(heap);
            Some(Value::Boolean(from.is_some_and(|from| from.extends(class))))
        }
        _ if class == Class::Math => call_math(heap, name, args)?,
        _ if class.is_number() => call_on_number_class(heap, class, name, args)?,
        _ => None,
    };
    result.ok_or_else(|| {
        let class = class.simple_name();
        Fault::unsupported(format!("the method {class}.{name}()"))
    })
}

fn call_on_number_class(
    heap: &mut Heap,
    class: Class,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let same_class = args.iter().all(|arg| arg.class(heap) == Some(class));
    Ok(Some(match (name, args) {
        ("parseInt" | "valueOf", [text]) | ("parseLong" | "valueOf", [text])
            if text.is_text(heap)
                && matches!(
                    (class, name),
                    (Class::Integer, "parseInt" | "valueOf")
                        | (Class::Long, "parseLong" | "valueOf")
                ) =>
        {
            let text = text.to_text(heap);
            // Unlike `toInteger`, these do not accept spaces.
            if text.units().any(|unit| unit <= 0x20) {
                let message = format!("For input string: \"{}\"", text.to_output());
                return Err(Fault::number_format(message));
            }
            parse_number(heap, &text, class)?
        }
        ("parseDouble" | "valueOf", [text]) if class == Class::Double && text.is_text(heap) => {
            let text = text.to_text(heap);
            parse_number(heap, &text, class)?
        }
        ("valueOf", [value]) if same_class => *value,
        ("compare", [a, b]) if same_class => Value::Integer(compare(heap, *a, *b)?),
        ("toString", [value]) if same_class => {
            let text = value.to_text(heap);
            heap.string(text)
        }
        ("toBinaryString", [Value::Integer(n)]) if class == Class::Integer => {
            heap.string(format!("{n:b}"))
        }
        ("toHexString", [Value::Integer(n)]) if class == Class::Integer => {
            heap.string(format!("{n:x}"))
        }
        ("toOctalString", [Value::Integer(n)]) if class == Class::Integer => {
            heap.string(format!("{n:o}"))
        }
        ("isNaN", [Value::Double(n)]) if class == Class::Double => Value::Boolean(n.is_nan()),
        _ => return Ok(None),
    }))
}

fn call_math(heap: &mut Heap, name: &str, args: &[Value]) -> Result<Option<Value>> {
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
    let classes: Vec<_> = args.iter().map(|arg| arg.class(heap)).collect();
    let Choice::Method(index) = choose(overloads, &classes) else {
        return Ok(None);
    };
    let args = cast_all(heap, args, overloads[index][0])?;
    Ok(Some(match (name, &args[..]) {
        ("abs", [n]) => absolute(heap, *n)?,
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
                (compare(heap, *a, *b)? > 0) == (name == "max")
            };
            if keep_first { *a } else { *b }
        }
        _ => return Ok(None),
    }))
}
