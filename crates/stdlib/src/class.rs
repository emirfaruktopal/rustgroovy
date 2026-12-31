use rustgroovy_runtime::{
    Array, Choice, Class, Fault, Host, Object, ROUNDING_MODES, Result, Value, choose, compare,
    decapitalized, items_of, java_equals, java_power, parse_number, to_java_text, to_text,
};

use crate::calendar;
use crate::cast_all;
use crate::number::{absolute, round_double, round_float};

/// `Class.name`
pub(crate) fn static_property(host: &mut dyn Host, class: Class, name: &str) -> Result<Value> {
    if let Some(value) = property_of_class(host, class, name) {
        return Ok(value);
    }
    Ok(match (class, name) {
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
        (Class::BigDecimal, _)
            if let Some(mode) = name.strip_prefix("ROUND_")
                && let Some(place) = ROUNDING_MODES.iter().position(|known| *known == mode) =>
        {
            Value::Integer(place as i32)
        }
        (Class::Closure, "OWNER_FIRST") => Value::Integer(0),
        (Class::Closure, "DELEGATE_FIRST") => Value::Integer(1),
        (Class::Closure, "OWNER_ONLY") => Value::Integer(2),
        (Class::Closure, "DELEGATE_ONLY") => Value::Integer(3),
        (Class::Closure, "TO_SELF") => Value::Integer(4),
        (Class::TimeZone, "SHORT") => Value::Integer(0),
        (Class::TimeZone, "LONG") => Value::Integer(1),
        (Class::TimeZone, "default") => return call_static(host, class, "getDefault", &[]),
        (Class::Calendar | Class::GregorianCalendar, "instance") => {
            return call_static(host, class, "getInstance", &[]);
        }
        (Class::Calendar | Class::GregorianCalendar, _)
            if let Some(number) = calendar::constant(class, name) =>
        {
            Value::Integer(number)
        }
        (Class::Math, "PI") => Value::Double(std::f64::consts::PI),
        (Class::Math, "E") => Value::Double(std::f64::consts::E),
        _ => {
            if has_constants(class)
                && let Some(value) = crate::time::static_property(host, class, name)
            {
                return Ok(value);
            }
            let class = class.simple_name();
            return Err(Fault::unsupported(format!("the property {class}.{name}")));
        }
    })
}

fn property_of_class(host: &mut dyn Host, class: Class, name: &str) -> Option<Value> {
    let above = class.superclass();
    // Other classes only know some of the classes above them here.
    let own = match class {
        Class::Defined(definition) if definition.index.is_some() => Some(definition),
        _ => None,
    };
    Some(match name {
        "name" => host.string(class.name()),
        "simpleName" => host.string(class.simple_name()),
        "typeName" => host.string(type_name(class)),
        "canonicalName" => match canonical_name(class) {
            Some(name) => host.string(name),
            None => Value::Null,
        },
        "packageName" => host.string(package_name(class)),
        "array" => Value::Boolean(class.element().is_some()),
        "componentType" => class.element().map_or(Value::Null, Value::Class),
        "primitive" => Value::Boolean(class.is_primitive()),
        "interface" => Value::Boolean(class.is_interface()),
        "enum" => Value::Boolean(above.is_some_and(|above| above.name() == "java.lang.Enum")),
        // The class above records is not known here.
        "superclass" if !own?.is_record => above.map_or(Value::Null, Value::Class),
        "interfaces" => {
            let mut interfaces = own?.interfaces.clone();
            if class.is_first_groovy_object() {
                interfaces.extend(Class::named("groovy.lang.GroovyObject"));
            }
            host.heap_mut().allocate(Object::Array(Array {
                class: Class::Class.array_of()?,
                items: interfaces.into_iter().map(Value::Class).collect(),
            }))
        }
        _ => return None,
    })
}

fn type_name(class: Class) -> String {
    match class.element() {
        Some(element) => format!("{}[]", type_name(element)),
        None => class.name().to_owned(),
    }
}

/// The name in code, which anonymous classes do not have.
fn canonical_name(class: Class) -> Option<String> {
    if let Some(element) = class.element() {
        return Some(format!("{}[]", canonical_name(element)?));
    }
    let (name, simple_name) = (class.name(), class.simple_name());
    let around = name.strip_suffix(simple_name)?;
    (!simple_name.is_empty()).then(|| around.replace('$', ".") + simple_name)
}

fn package_name(class: Class) -> &'static str {
    match class.element() {
        Some(element) => package_name(element),
        None if class.is_primitive() => "java.lang",
        None => class
            .name()
            .rsplit_once('.')
            .map_or("", |(package, _)| package),
    }
}

fn has_constants(class: Class) -> bool {
    class.is_time()
        || matches!(
            class,
            Class::RoundingMode
                | Class::Locale
                | Class::Date
                | Class::TimeZone
                | Class::Calendar
                | Class::GregorianCalendar
        )
}

/// `System.name(args)`
fn call_system(host: &mut dyn Host, name: &str, args: &[Value]) -> Result<Option<Value>> {
    /// The starts of the names that Java itself or Groovy sets.
    const RESERVED: &[&str] = &[
        "awt.", "file.", "ftp.", "groovy.", "http.", "java.", "jdk.", "line.", "native.", "os.",
        "path.", "program.", "script.", "socks", "stderr.", "stdin.", "stdout.", "sun.", "tools.",
        "user.",
    ];
    let line_end = if cfg!(windows) { "\r\n" } else { "\n" };
    let (key, default) = match (name, args) {
        ("lineSeparator", []) => return Ok(Some(host.string(line_end))),
        ("getProperty", [key]) if key.is_text(host.heap()) => (*key, Value::Null),
        ("getProperty", [key, default])
            if key.is_text(host.heap())
                && (*default == Value::Null || default.is_text(host.heap())) =>
        {
            (*key, *default)
        }
        _ => return Ok(None),
    };
    let key = to_text(host, key)?.to_output();
    let path = |path: std::path::PathBuf| path.to_str().map(str::to_owned);
    let value = match key.as_str() {
        "" => return Err(Fault::illegal_argument("key can't be empty")),
        "file.separator" => Some(std::path::MAIN_SEPARATOR.to_string()),
        "path.separator" => Some(if cfg!(windows) { ";" } else { ":" }.to_owned()),
        "line.separator" => Some(line_end.to_owned()),
        // Java does not look at `TMPDIR` there.
        "java.io.tmpdir" if cfg!(target_os = "linux") => Some("/tmp".to_owned()),
        "java.io.tmpdir" => path(std::env::temp_dir()),
        "user.dir" => std::env::current_dir().ok().and_then(path),
        "os.name" if cfg!(target_os = "linux") => Some("Linux".to_owned()),
        "os.name" if cfg!(target_os = "macos") => Some("Mac OS X".to_owned()),
        _ if RESERVED.iter().any(|start| key.starts_with(start)) => None,
        _ if default == Value::Null => return Ok(Some(Value::Null)),
        _ => {
            let text = to_text(host, default)?;
            return Ok(Some(host.string(text)));
        }
    };
    match value {
        Some(value) => Ok(Some(host.string(value))),
        None => host.unsupported(&format!("the system property {key}")),
    }
}

/// `Class.name(args)`
pub(crate) fn call_static(
    host: &mut dyn Host,
    class: Class,
    name: &str,
    args: &[Value],
) -> Result<Value> {
    let result = match (name, args) {
        (
            "getName" | "getSimpleName" | "getTypeName" | "getCanonicalName" | "getPackageName"
            | "getComponentType" | "getSuperclass" | "getInterfaces" | "isArray" | "isPrimitive"
            | "isInterface" | "isEnum",
            [],
        ) => {
            let property = name.trim_start_matches("get").trim_start_matches("is");
            property_of_class(host, class, &decapitalized(property))
        }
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
            let is_instance = from.map_or(Ok(false), |from| host.is_subclass(from, class));
            Some(Value::Boolean(is_instance?))
        }
        ("isCase", [value]) => {
            let found = rustgroovy_runtime::is_case(host, Value::Class(class), *value)?;
            Some(Value::Boolean(found))
        }
        // The locales that exist here format in the same way.
        ("format", [locale, args @ ..])
            if class == Class::String && locale.is(host.heap(), Class::Locale) =>
        {
            return call_static(host, class, name, args);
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
            let chars = Class::PrimitiveChar.array_of();
            let text = if value.class(host.heap()) == chars {
                to_text(host, *value)?
            } else {
                to_java_text(host, *value)?
            };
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
        (_, [Value::Character(unit)]) if class == Class::Character => call_character(name, *unit),
        _ if class == Class::Math => call_math(host, name, args)?,
        _ if class == Class::JsonOutput => crate::json::call_output(host, name, args)?,
        _ if class == Class::System => call_system(host, name, args)?,
        _ if has_constants(class) => crate::time::call_static(host, class, name, args)?,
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
    let classes: Vec<_> = args
        .iter()
        .map(|arg| arg.class(host.heap()).into())
        .collect();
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

/// `Character.isLetter(unit)` and similar methods. The categories of other
/// characters than ASCII are only known in part.
fn call_character(name: &str, unit: u16) -> Option<Value> {
    let letter = char::from_u32(unit.into())?;
    if !letter.is_ascii() && letter > '\u{24f}' {
        return None;
    }
    // Every alphabetic character up to here is a letter.
    let is_letter = letter.is_alphabetic();
    let is_digit = letter.is_ascii_digit();
    Some(Value::Boolean(match name {
        "isLetter" | "isAlphabetic" => is_letter,
        "isDigit" => is_digit,
        "isLetterOrDigit" => is_letter || is_digit,
        "isUpperCase" => letter.is_uppercase(),
        "isLowerCase" => letter.is_lowercase(),
        "isWhitespace" => matches!(letter, '\t'..='\r' | '\u{1c}'..='\u{20}'),
        "toUpperCase" | "toLowerCase" if letter.is_ascii() => {
            let changed = match name {
                "toUpperCase" => letter.to_ascii_uppercase(),
                _ => letter.to_ascii_lowercase(),
            };
            return Some(Value::Character(changed as u16));
        }
        _ => return None,
    }))
}
