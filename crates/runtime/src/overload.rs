//! Choosing between methods with the same name.
//!
//! The distances follow `org.codehaus.groovy.runtime.MetaClassHelper` from
//! Apache Groovy, see the NOTICE file.

use crate::{Class, is_assignable};

/// The method that a call reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// The method at this index.
    Method(usize),
    /// No method accepts the arguments.
    None,
    /// Several methods fit equally well, which is an error in Groovy.
    Ambiguous,
}

/// Chooses the method for a call with arguments of these classes, where `None`
/// stands for `null`. `methods` are the parameters of each method.
pub fn choose(methods: &[&[Class]], args: &[Option<Class>]) -> Choice {
    if args.is_empty() {
        return match methods {
            _ if let Some(index) = methods.iter().position(|params| params.is_empty()) => {
                Choice::Method(index)
            }
            // A single parameter receives null.
            [[param]] if !param.is_primitive() => Choice::Method(0),
            [] | [_] => Choice::None,
            _ => Choice::Ambiguous,
        };
    }
    let accepts = |params: &[Class]| {
        params.len() == args.len() && params.iter().zip(args).all(|(p, a)| is_assignable(*p, *a))
    };
    let mut closest = Vec::new();
    let mut shortest = u64::MAX;
    for (index, params) in methods.iter().enumerate() {
        if !accepts(params) {
            continue;
        }
        let distance = params.iter().zip(args).map(|(p, a)| distance(*p, *a)).sum();
        if distance < shortest {
            closest.clear();
            shortest = distance;
        }
        if distance == shortest {
            closest.push(index);
        }
    }
    // Among equally close methods, one that accepts more than another loses.
    let mut index = 0;
    while closest.len() > 1 && index < closest.len() {
        let wide = methods[closest[index]];
        let narrower = closest.iter().any(|&other| {
            let params = methods[other];
            let fits = |(wide, narrow): (&Class, &Class)| {
                wide == narrow || is_assignable(*wide, Some(narrow.boxed()))
            };
            params != wide && wide.iter().zip(params).all(fits)
        });
        if narrower {
            closest.remove(index);
        } else {
            index += 1;
        }
    }
    match closest[..] {
        [] => Choice::None,
        [index] => Choice::Method(index),
        _ => Choice::Ambiguous,
    }
}

const PRIMITIVE_SHIFT: u32 = 21;
const OBJECT_SHIFT: u32 = 23;

/// Makes the conversions that lose digits worse than any other.
const LOSSY: u64 = 1 << 10;

/// The order of the rows and columns of [`DISTANCES`].
const CLASSES: [Class; 20] = [
    Class::PrimitiveBoolean,
    Class::Boolean,
    Class::PrimitiveByte,
    Class::Byte,
    Class::PrimitiveShort,
    Class::Short,
    Class::PrimitiveChar,
    Class::Character,
    Class::PrimitiveInt,
    Class::Integer,
    Class::PrimitiveLong,
    Class::Long,
    Class::BigInteger,
    Class::PrimitiveFloat,
    Class::Float,
    Class::PrimitiveDouble,
    Class::Double,
    Class::BigDecimal,
    Class::Number,
    Class::Object,
];

/// A row for each class of arguments, and a column for each parameter type.
#[rustfmt::skip]
const DISTANCES: [(Class, [u64; 20]); 10] = [
    (Class::Boolean,    [ 1,  0,  3,  4,  5,  6,  7,  8,  9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19,  2]),
    (Class::Byte,       [18, 19,  1,  0,  2,  3, 16, 17,  4,  5,  6,  7,  8,  9, 10, 11, 12, 13, 14, 15]),
    (Class::Short,      [18, 19, 14, 15,  1,  0, 16, 17,  2,  3,  4,  5,  6,  7,  8,  9, 10, 11, 12, 13]),
    (Class::Character,  [18, 19, 16, 17, 14, 15,  1,  0,  2,  3,  4,  5,  6,  7,  8,  9, 10, 11, 12, 13]),
    (Class::Integer,    [18, 19, 14, 15, 12, 13, 16, 17,  1,  0,  2,  3,  4,  5,  6,  7,  8,  9, 10, 11]),
    (Class::Long,       [18, 19, 14, 15, 12, 13, 16, 17, 10, 11,  1,  0,  2,  3,  4,  5,  6,  7,  8,  9]),
    (Class::BigInteger, [18, 19,  9, 10,  7,  8, 16, 17,  5,  6,  3,  4,  0, 14 + LOSSY, 15 + LOSSY, 12, 13, 11, 1, 2]),
    (Class::Float,      [18, 19, 14, 15, 12, 13, 16, 17, 10, 11,  8,  9,  7,  1,  0,  2,  3,  4,  5,  6]),
    (Class::Double,     [18, 19, 14, 15, 12, 13, 16, 17, 10, 11,  8,  9,  7,  5,  6,  1,  0,  2,  3,  4]),
    (Class::BigDecimal, [18, 19, 14, 15, 12, 13, 16, 17, 10, 11,  8,  9,  7, 5 + LOSSY, 6 + LOSSY, 3, 4, 0, 1, 2]),
];

fn distance(param: Class, arg: Option<Class>) -> u64 {
    if arg == Some(param) {
        return 0;
    }
    let is_interface = matches!(param, Class::CharSequence | Class::Comparable);
    let Some(arg) = arg else {
        return match param {
            _ if is_interface => 2,
            Class::Object => 1,
            _ => (2 * superclasses(param)) << OBJECT_SHIFT,
        };
    };
    if is_interface {
        return if arg == Class::GStringImpl { 2 } else { 1 };
    }
    if let Some((_, row)) = DISTANCES.iter().find(|(class, _)| *class == arg)
        && let Some(column) = CLASSES.iter().position(|class| *class == param)
    {
        return row[column] << PRIMITIVE_SHIFT;
    }
    let steps = match (arg, param) {
        (Class::GStringImpl, Class::String) => 3 + 2,
        _ => 3 * (superclasses(arg) - superclasses(param)),
    };
    (CLASSES.len() as u64 + 1 + steps) << OBJECT_SHIFT
}

/// How many classes are above this one.
fn superclasses(class: Class) -> u64 {
    match class.boxed() {
        Class::Object => 0,
        // Between these and Object is `GroovyObjectSupport`.
        Class::GStringImpl => 3,
        Class::GString => 2,
        class if class.is_number() && class != Class::Number => 2,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn method(methods: &[&[Class]], args: &[Option<Class>]) -> usize {
        match choose(methods, args) {
            Choice::Method(index) => index,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn prefers_the_closest_parameter() {
        use Class::{
            BigDecimal, BigInteger, Character, Comparable, Double, GStringImpl, Integer, Long,
            Number, Object, PrimitiveDouble, PrimitiveInt, PrimitiveLong, String,
        };
        let methods: &[&[Class]] = &[&[PrimitiveInt], &[String], &[Object], &[PrimitiveLong]];
        assert_eq!(method(methods, &[Some(Integer)]), 0);
        assert_eq!(method(methods, &[Some(GStringImpl)]), 1);
        assert_eq!(method(methods, &[Some(BigDecimal)]), 2);
        assert_eq!(method(methods, &[Some(Long)]), 3);
        assert_eq!(method(methods, &[Some(Character)]), 2);
        assert_eq!(method(methods, &[None]), 2);

        assert_eq!(method(&[&[Number], &[Comparable]], &[Some(Integer)]), 1);
        let methods: &[&[Class]] = &[&[PrimitiveDouble], &[BigDecimal]];
        assert_eq!(method(methods, &[Some(Integer)]), 0);
        assert_eq!(method(methods, &[Some(Double)]), 0);
        assert_eq!(method(methods, &[Some(BigInteger)]), 1);
    }

    #[test]
    fn reports_ties() {
        use Class::{Integer, Object, PrimitiveInt};
        let methods: &[&[Class]] = &[&[Object, PrimitiveInt], &[PrimitiveInt, Object]];
        let args = [Some(Integer), Some(Integer)];
        assert_eq!(choose(methods, &args), Choice::Ambiguous);
    }

    #[test]
    fn a_missing_argument_is_null() {
        assert_eq!(choose(&[&[Class::Object]], &[]), Choice::Method(0));
        assert_eq!(choose(&[&[Class::PrimitiveInt]], &[]), Choice::None);
        assert_eq!(choose(&[&[Class::Object], &[]], &[]), Choice::Method(1));
    }
}
