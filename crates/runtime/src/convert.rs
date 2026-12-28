//! Conversions between classes.

use num_bigint::BigInt;

use crate::methods::type_list;
use crate::{
    Array, BigDecimal, Class, Closure, ClosureKind, Fault, Heap, Host, Object, Result, Text, Value,
    class_name, double_to_string, float_to_string, items_of, new_set, to_int, to_java_text,
    to_long, to_text,
};

/// Converts a value that is assigned to a variable, passed to a parameter or
/// returned from a method of type `class`. `(class) value` does the same.
pub fn cast(host: &mut dyn Host, value: Value, class: Class) -> Result<Value> {
    let Some(from) = value.class(host.heap()) else {
        return match class {
            Class::PrimitiveBoolean => Ok(Value::Boolean(false)),
            Class::PrimitiveChar => host.unsupported("null as a char"),
            Class::PrimitiveFloat => Ok(Value::Float(f32::NAN)),
            Class::PrimitiveDouble => Ok(Value::Double(f64::NAN)),
            _ if class.is_primitive() => Err(Fault::cast(host, value, class)),
            _ => Ok(Value::Null),
        };
    };
    if host.is_subclass(from, class.boxed())? {
        return Ok(value);
    }
    check_java(host, from, class)?;
    match class {
        Class::String => {
            let text = to_text(host, value)?;
            Ok(host.string(text))
        }
        Class::PrimitiveBoolean | Class::Boolean => Ok(Value::Boolean(is_true(host, value)?)),
        Class::Character | Class::PrimitiveChar => {
            let value = plain_text(host, value)?;
            to_character(host, value)
        }
        Class::Class => host.unsupported("finding classes by name"),
        _ if class.element().is_some() => {
            let items = array_items(host, value, from)?;
            to_array(host, items, class, cast)
        }
        _ if from == Class::Closure && class.functional().is_some() => proxy(host, value, class),
        _ if class.extends(Class::Iterable) && !class.extends(Class::Range) => {
            to_collection(host, value, from, class)
        }
        _ if class.boxed().is_number() && class != Class::Number => {
            let value = plain_text(host, value)?;
            let number = match single_unit(host, value)? {
                Some(unit) => Value::Integer(unit.into()),
                None if from.is_number() => value,
                None => return Err(cast_error(host, value, class)),
            };
            to_number(host.heap_mut(), number, class.boxed())
        }
        _ if class.is_enum() && value.is_text(host.heap()) => {
            host.invoke(Value::Class(class), "valueOf", &[value])
        }
        _ if class.index().is_some()
            && !class.is_enum()
            && !class.is_interface()
            && (from.extends(Class::Collection) || from.extends(Class::Map)) =>
        {
            construct_from(host, value, from, class)
        }
        _ => Err(cast_error(host, value, class)),
    }
}

/// Refuses the conversions to Java classes that are more than a check.
fn check_java(host: &dyn Host, from: Class, class: Class) -> Result<()> {
    let converts = (from == Class::Closure && class.functional().is_none())
        || from.element().is_some()
        || [Class::Collection, Class::Map, Class::CharSequence]
            .iter()
            .any(|above| from.extends(*above));
    if class.is_java() && converts {
        let (from, class) = (from.name(), class.name());
        return host.unsupported(&format!("converting {from} to the Java class {class}"));
    }
    Ok(())
}

/// Makes an object of an interface whose abstract methods call a closure.
fn proxy(host: &mut dyn Host, value: Value, class: Class) -> Result<Value> {
    if !class.is_interface() || matches!(class, Class::Comparable | Class::Iterable) {
        return host.unsupported(&format!("a closure as an object of {}", class.name()));
    }
    let closure = value.as_closure(host.heap()).expect("a closure").clone();
    let proxy = Closure {
        kind: ClosureKind::Proxy(class, value),
        max_params: class.functional().unwrap_or(0),
        ..closure
    };
    Ok(host.heap_mut().allocate(Object::Closure(Box::new(proxy))))
}

/// Creates an object of a script class with the items of a list as the
/// arguments of its constructor, or with the properties in a map.
fn construct_from(host: &mut dyn Host, value: Value, from: Class, class: Class) -> Result<Value> {
    let is_map = from.extends(Class::Map);
    let args = if is_map {
        vec![value]
    } else {
        items_of(host, value)?
    };
    match host.construct(class, &args) {
        Err(fault) if is_missing_constructor(&fault) => Err(cast_error(host, value, class)),
        result => result,
    }
}

fn is_missing_constructor(fault: &Fault) -> bool {
    matches!(
        fault,
        Fault::Exception {
            class: "groovy.lang.GroovyRuntimeException",
            message: Some(message),
        } if message.starts_with("Could not find matching constructor")
    )
}

/// The items of the array that a value is converted to.
fn array_items(host: &mut dyn Host, value: Value, from: Class) -> Result<Vec<Value>> {
    if value.is_text(host.heap()) {
        let text = to_text(host, value)?;
        let units = text.units();
        let chars = units.map(|unit| host.string(Text::from_units([unit])));
        return Ok(chars.collect());
    }
    if from.element().is_some() || from.extends(Class::Collection) || from.extends(Class::Map) {
        return items_of(host, value);
    }
    let has_items = from.extends(Class::Iterable) || matches!(from, Class::Class | Class::File);
    if has_items || from.is_java() {
        return host.unsupported("converting this value to an array");
    }
    Ok(vec![value])
}

/// Makes an array of items that `convert` converts to the class of its items.
fn to_array(
    host: &mut dyn Host,
    mut items: Vec<Value>,
    class: Class,
    convert: fn(&mut dyn Host, Value, Class) -> Result<Value>,
) -> Result<Value> {
    if let Some(element) = class.element().filter(|element| *element != Class::Object) {
        for item in &items {
            host.keep(*item);
        }
        for item in &mut items {
            *item = match *item {
                Value::Null if element == Class::PrimitiveChar => Value::Character(0),
                item => convert(host, item, element)?,
            };
            host.keep(*item);
        }
    }
    let array = Object::Array(Array { class, items });
    Ok(host.heap_mut().allocate(array))
}

/// Converts a value to a class that implements `Iterable`.
fn to_collection(host: &mut dyn Host, value: Value, from: Class, class: Class) -> Result<Value> {
    let is_array = from.element().is_some();
    if !is_array && !from.extends(Class::Collection) {
        return Err(cast_error(host, value, class));
    }
    let as_set = matches!(class, Class::Set | Class::HashSet | Class::LinkedHashSet);
    if as_set && (class != Class::HashSet || !is_array) {
        let items = items_of(host, value)?;
        return new_set(host, Class::LinkedHashSet, &items);
    }
    match class {
        Class::List | Class::Collection | Class::Iterable if is_array => {
            let items = items_of(host, value)?;
            Ok(host.list(items))
        }
        Class::ArrayList => {
            let items = items_of(host, value)?;
            Ok(host.list(items))
        }
        _ => Err(cast_error(host, value, class)),
    }
}

/// For numbers, Groovy turns a `GString` into a `String` before it notices the
/// problem. For other classes, it looks for a constructor with the items of a
/// list as arguments.
fn cast_error(host: &mut dyn Host, value: Value, class: Class) -> Box<Fault> {
    let from = value.class(host.heap()).unwrap_or(Class::Object);
    let is_map = from.extends(Class::Map);
    let is_collection = is_map || from.extends(Class::Collection);
    if is_collection && !class.boxed().is_number() && !class.is_enum() {
        if !class.is_interface() && class.index().is_none() {
            return Fault::unsupported("calling a constructor with a list or map");
        }
        return match constructor_error(host, value, is_map, class) {
            Ok(message) => Fault::cast_message(message),
            Err(fault) => fault,
        };
    }
    let text = if class.boxed().is_number() {
        plain_text(host, value)
    } else {
        Ok(value)
    };
    let is_single = |text: Value| text.as_string(host.heap()).is_some_and(|t| t.len() == 1);
    match text {
        Ok(text) if class == Class::Number && is_single(text) => Fault::cast(host, value, class),
        Ok(text) => Fault::cast(host, text, class),
        Err(fault) => fault,
    }
}

/// Turns a `GString` into a `String`, so that the closures in it run only once.
fn plain_text(host: &mut dyn Host, value: Value) -> Result<Value> {
    if !value.is_text(host.heap()) || value.as_string(host.heap()).is_some() {
        return Ok(value);
    }
    let text = to_text(host, value)?;
    Ok(host.string(text))
}

fn constructor_error(
    host: &mut dyn Host,
    value: Value,
    is_map: bool,
    class: Class,
) -> Result<String> {
    let args = if is_map {
        vec![value]
    } else {
        items_of(host, value)?
    };
    let text = to_java_text(host, value)?.to_output();
    let args = type_list(host, &args);
    let (from, target) = (class_name(host, value), class.name());
    Ok(format!(
        "Cannot cast object '{text}' with class '{from}' to class '{target}' due to: \
         groovy.lang.GroovyRuntimeException: Could not find matching constructor for: \
         {target}({args})"
    ))
}

/// The unit of a character or of a string with one character.
fn single_unit(host: &mut dyn Host, value: Value) -> Result<Option<u16>> {
    if let Value::Character(unit) = value {
        return Ok(Some(unit));
    }
    if !value.is_text(host.heap()) {
        return Ok(None);
    }
    let text = to_text(host, value)?;
    Ok((text.len() == 1).then(|| text.unit(0)))
}

fn to_character(host: &mut dyn Host, value: Value) -> Result<Value> {
    if let Some(unit) = single_unit(host, value)? {
        return Ok(Value::Character(unit));
    }
    if let Some(n) = to_int(host.heap(), value) {
        return Ok(Value::Character(n as u16));
    }
    let text = to_java_text(host, value)?;
    if text.len() == 1 {
        return Ok(Value::Character(text.unit(0)));
    }
    let text = host.string(text);
    Err(Fault::cast(host, text, Class::PrimitiveChar))
}

/// Whether the value counts as true in a condition.
pub fn is_true(host: &mut dyn Host, value: Value) -> Result<bool> {
    Ok(match value {
        Value::Null => false,
        Value::Boolean(value) => value,
        Value::Character(unit) => unit != 0,
        Value::Byte(n) => n != 0,
        Value::Short(n) => n != 0,
        Value::Integer(n) => n != 0,
        Value::Long(n) => n != 0,
        Value::Float(n) => n != 0.0 && !n.is_nan(),
        Value::Double(n) => n != 0.0 && !n.is_nan(),
        Value::Class(_) | Value::Script => true,
        Value::Object(handle) => match host.heap().get(handle) {
            Object::String(text) => !text.is_empty(),
            Object::GString(_) => !to_text(host, value)?.is_empty(),
            Object::BigInteger(n) => *n != BigInt::ZERO,
            Object::BigDecimal(n) => n.signum() != 0,
            Object::List(list) => !list.items.is_empty(),
            Object::SubList(_) => !items_of(host, value)?.is_empty(),
            Object::Array(array) => !array.items.is_empty(),
            Object::Range(range) => !range.is_empty(),
            Object::View(view) => !host.table(view.map).is_empty(),
            Object::Map(_) | Object::Set(_) | Object::MapWithDefault { .. } => {
                !host.table(value).is_empty()
            }
            Object::Buffer(buffer) => !buffer.text.is_empty(),
            Object::Matcher(_) => host.matcher_mut(value).find(),
            Object::Instance(_) if host.heap().java_collection(value).is_some() => {
                host.invoke(value, "isEmpty", &[])? == Value::Boolean(false)
            }
            Object::Instance(_) => {
                let result = host.invoke(value, "asBoolean", &[])?;
                result == Value::Boolean(true)
            }
            Object::Iterator(cursor) => cursor.clone().has_next(host)?,
            Object::Entry(_)
            | Object::Pattern(_)
            | Object::File(_)
            | Object::Writer(_)
            | Object::Json(_)
            | Object::BitSet(_)
            | Object::Time(_)
            | Object::Closure(_)
            | Object::Variable(_)
            | Object::MetaClass { .. } => true,
        },
    })
}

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
pub fn cast_argument(host: &mut dyn Host, value: Value, class: Class) -> Result<Value> {
    let fraction = match value {
        Value::Float(n) => f64::from(n),
        Value::Double(n) => n,
        _ => return cast(host, value, class),
    };
    if class != Class::BigDecimal {
        return cast(host, value, class);
    }
    // Unlike other conversions, this one keeps the exact value.
    let exact =
        BigDecimal::from_double(fraction).ok_or_else(|| Fault::number_format("Infinite or NaN"))?;
    Ok(host.heap_mut().big_decimal(exact))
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
pub fn convert_as(host: &mut dyn Host, value: Value, class: Class) -> Result<Value> {
    let Some(from) = value.class(host.heap()) else {
        return match class {
            Class::PrimitiveBoolean => Ok(Value::Boolean(false)),
            _ if class.is_primitive() => host.unsupported("`null as` a primitive type"),
            _ => Ok(Value::Null),
        };
    };
    let boxed = class.boxed();
    let is_collection = from.extends(Class::Collection);
    let copies = is_collection && boxed == Class::List && !from.extends(Class::List);
    if host.is_subclass(from, boxed)?
        && !copies
        && !(is_collection && boxed.extends(Class::HashSet))
    {
        return Ok(value);
    }
    if boxed == Class::Boolean {
        return Ok(Value::Boolean(is_true(host, value)?));
    }
    if value.is_text(host.heap()) && (boxed.is_number() || boxed == Class::Character) {
        let text = to_text(host, value)?;
        return match boxed {
            Class::Character if text.is_empty() && from == Class::String => Err(Fault::exception(
                "java.lang.StringIndexOutOfBoundsException",
                "Index 0 out of bounds for length 0",
            )),
            Class::Character if from == Class::GStringImpl => cast(host, value, class),
            Class::Character => Ok(Value::Character(text.unit(0))),
            Class::Number => {
                let text = host.string(text);
                Err(Fault::cast(host, text, boxed))
            }
            _ => parse_number(host.heap_mut(), &text, boxed),
        };
    }
    let is_array = from.element().is_some();
    match boxed {
        _ if boxed.element().is_some() && is_collection => {
            let items = items_of(host, value)?;
            to_array(host, items, class, |host, item, class| {
                let is_number = item.is(host.heap(), Class::Number);
                if class.is_primitive()
                    && !is_number
                    && !item.is_text(host.heap())
                    && item != Value::Null
                {
                    cast(host, item, class)
                } else {
                    convert_as(host, item, class)
                }
            })
        }
        _ if boxed.element().is_some()
            && (from.extends(Class::Map)
                || matches!(
                    from,
                    Class::Closure | Class::StringBuilder | Class::StringBuffer
                )) =>
        {
            host.unsupported("converting this value to an array")
        }
        Class::Double if matches!(value, Value::Float(_)) => Ok(widen_float(value)),
        Class::Double => match crate::to_double(host.heap(), value) {
            Some(number) => Ok(Value::Double(number)),
            None => cast(host, value, boxed),
        },
        Class::List | Class::ArrayList
            if is_collection
                || is_array
                || (boxed == Class::List && value.is_text(host.heap())) =>
        {
            let items = if value.is_text(host.heap()) {
                array_items(host, value, from)?
            } else {
                items_of(host, value)?
            };
            Ok(host.list(items))
        }
        Class::Set | Class::LinkedHashSet | Class::HashSet if is_collection || is_array => {
            let items = items_of(host, value)?;
            let of_objects = is_array && !from.is_primitive_array();
            let hashed = boxed == Class::HashSet || (of_objects && boxed == Class::Set);
            let class = if hashed {
                Class::HashSet
            } else {
                Class::LinkedHashSet
            };
            new_set(host, class, &items)
        }
        _ if boxed.is_enum() && from.extends(Class::Map) => {
            host.unsupported("converting a map to an enum")
        }
        _ if from == Class::Closure
            && boxed.is_interface()
            && (boxed.definition().is_some() || boxed.functional().is_some()) =>
        {
            proxy(host, value, boxed)
        }
        // Groovy would make a proxy.
        _ if boxed.is_interface() => host.unsupported("objects that act as an interface"),
        _ => cast(host, value, boxed),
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
