//! Methods of `BitSet`.

use rustgroovy_runtime::{BitSet, Class, Fault, Host, Object, Range, Result, Value};

use crate::index::{borders, place};

/// `new BitSet(...)`, or `None` if Java has no such constructor.
pub(crate) fn new(host: &mut dyn Host, args: &[Value]) -> Result<Option<Value>> {
    let bits = match int_args(args)[..] {
        [] => BitSet::default(),
        [Value::Integer(size)] => match usize::try_from(size) {
            Ok(size) => BitSet::with_size(size),
            Err(_) => {
                let class = "java.lang.NegativeArraySizeException";
                return Err(Fault::exception(class, format!("nbits < 0: {size}")));
            }
        },
        _ => return Ok(None),
    };
    Ok(Some(allocate(host, bits)))
}

fn allocate(host: &mut dyn Host, bits: BitSet) -> Value {
    host.heap_mut().allocate(Object::BitSet(bits))
}

/// Java widens smaller integers.
fn int_args(args: &[Value]) -> Vec<Value> {
    let widen = |arg: &Value| match *arg {
        Value::Byte(n) => Value::Integer(n.into()),
        Value::Short(n) => Value::Integer(n.into()),
        other => other,
    };
    args.iter().map(widen).collect()
}

fn check(name: &str, at: i64) -> Result<usize> {
    usize::try_from(at).map_err(|_| Fault::out_of_bounds(format!("{name} < 0: {at}")))
}

fn check_range(from: i64, to: i64) -> Result<(usize, usize)> {
    let range = (check("fromIndex", from)?, check("toIndex", to)?);
    if from > to {
        let message = format!("fromIndex: {from} > toIndex: {to}");
        return Err(Fault::out_of_bounds(message));
    }
    Ok(range)
}

fn as_range(host: &dyn Host, value: Value) -> Option<Range> {
    match host.object(value) {
        Some(Object::Range(range)) if range.class == Class::IntRange => Some(range.clone()),
        _ => None,
    }
}

/// `bits[range]`
fn part(host: &dyn Host, bits: &BitSet, range: &Range) -> Result<BitSet> {
    let (from, to, reverse) = borders(host, range, bits.length())?;
    let mut part = BitSet::default();
    for (index, at) in (from..to).enumerate() {
        let at = if reverse { to - 1 - index as i64 } else { at };
        if bits.get(check("bitIndex", at)?) {
            part.set(index, index + 1, true);
        }
    }
    Ok(part)
}

/// Calls a method of a `BitSet`, or returns `None` if it is not implemented.
pub(crate) fn call(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let Some(Object::BitSet(bits)) = host.object(receiver) else {
        return Ok(None);
    };
    let found = |at: Option<usize>| Value::Integer(at.map_or(-1, |at| at as i32));
    let args = int_args(args);
    Ok(Some(match (name, &args[..]) {
        ("get", [Value::Integer(at)]) => Value::Boolean(bits.get(check("bitIndex", (*at).into())?)),
        ("get", [Value::Integer(from), Value::Integer(to)]) => {
            let (from, to) = check_range((*from).into(), (*to).into())?;
            let part = bits.part(from, to);
            allocate(host, part)
        }
        ("getAt", [Value::Integer(at)]) => Value::Boolean(bits.get(place(*at, bits.length())?)),
        ("getAt", [range]) if let Some(range) = as_range(host, *range) => {
            let part = part(host, bits, &range)?;
            allocate(host, part)
        }
        ("putAt", [range, Value::Boolean(value)]) if let Some(range) = as_range(host, *range) => {
            let (from, to, _) = borders(host, &range, bits.length())?;
            let (from, to) = check_range(from, to)?;
            change(host, receiver, |bits| bits.set(from, to, *value))
        }
        ("length", []) => Value::Integer(bits.length() as i32),
        ("size", []) => Value::Integer(bits.size() as i32),
        ("cardinality", []) => Value::Integer(bits.cardinality() as i32),
        ("isEmpty", []) => Value::Boolean(bits.length() == 0),
        ("nextSetBit" | "nextClearBit", [Value::Integer(from)]) => {
            found(bits.next(check("fromIndex", (*from).into())?, name == "nextSetBit"))
        }
        ("previousSetBit" | "previousClearBit", [Value::Integer(from)]) => match *from {
            -1 => Value::Integer(-1),
            ..-1 => return Err(Fault::out_of_bounds(format!("fromIndex < -1: {from}"))),
            _ => found(bits.previous(*from as usize, name == "previousSetBit")),
        },
        ("intersects" | "and" | "or" | "xor" | "andNot", [other]) => {
            let Some(Object::BitSet(other)) = host.object(*other) else {
                return Ok(None);
            };
            if name == "intersects" {
                return Ok(Some(Value::Boolean(bits.intersects(other))));
            }
            let other = other.clone();
            if name == "andNot" {
                return Ok(Some(change(host, receiver, |bits| bits.and_not(&other))));
            }
            // Groovy has methods of its own that leave the receiver alone.
            let mut result = copy(host, receiver);
            match name {
                "and" => result.and(&other),
                "or" => result.or(&other),
                _ => result.xor(&other),
            }
            allocate(host, result)
        }
        ("bitwiseNegate", []) => {
            let mut result = copy(host, receiver);
            let (from, to) = check_range(0, result.size() as i64 - 1)?;
            result.flip(from, to);
            allocate(host, result)
        }
        ("clone", []) => {
            let result = copy(host, receiver);
            allocate(host, result)
        }
        ("set" | "putAt", [Value::Integer(at), Value::Boolean(value)]) => {
            let at = check("bitIndex", (*at).into())?;
            change(host, receiver, |bits| bits.set(at, at + 1, *value))
        }
        ("set" | "clear" | "flip", [Value::Integer(at)]) => {
            let at = check("bitIndex", (*at).into())?;
            change(host, receiver, |bits| match name {
                "flip" => bits.flip(at, at + 1),
                _ => bits.set(at, at + 1, name == "set"),
            })
        }
        ("set" | "clear" | "flip", [Value::Integer(from), Value::Integer(to)]) => {
            let (from, to) = check_range((*from).into(), (*to).into())?;
            change(host, receiver, |bits| match name {
                "flip" => bits.flip(from, to),
                _ => bits.set(from, to, name == "set"),
            })
        }
        (
            "set",
            [
                Value::Integer(from),
                Value::Integer(to),
                Value::Boolean(value),
            ],
        ) => {
            let (from, to) = check_range((*from).into(), (*to).into())?;
            change(host, receiver, |bits| bits.set(from, to, *value))
        }
        ("get" | "set" | "flip", []) => {
            return host.unsupported("this method of BitSet without arguments");
        }
        ("clear", []) => change(host, receiver, |bits| bits.set(0, bits.size(), false)),
        _ => return Ok(None),
    }))
}

fn copy(host: &mut dyn Host, receiver: Value) -> BitSet {
    match host.heap_mut().object_mut(receiver) {
        Some(Object::BitSet(bits)) => bits.copy(),
        _ => BitSet::default(),
    }
}

fn change(host: &mut dyn Host, receiver: Value, change: impl FnOnce(&mut BitSet)) -> Value {
    if let Some(Object::BitSet(bits)) = host.heap_mut().object_mut(receiver) {
        let size = bits.size();
        change(bits);
        let added = bits.size() - size;
        host.heap_mut().grew(added / 8);
    }
    Value::Null
}
