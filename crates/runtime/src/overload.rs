//! Choosing between methods with the same name.
//!
//! The distances follow `org.codehaus.groovy.runtime.MetaClassHelper` from
//! Apache Groovy, see the NOTICE file.

use crate::{Class, methods};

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

/// What the choice of a method depends on in an argument.
#[derive(Debug, Clone, Copy)]
pub struct Argument {
    /// The class, or `None` for `null`. For an argument that is written as a
    /// cast, this is the class of the cast, which can be a primitive type.
    pub class: Option<Class>,
    /// For a closure, the number of its parameters if there is only one.
    pub params: Option<usize>,
}

impl From<Option<Class>> for Argument {
    fn from(class: Option<Class>) -> Self {
        Self {
            class,
            params: None,
        }
    }
}

/// Chooses the method for a call with these arguments. `methods` are the
/// parameters of each method, in the order that Groovy has them.
pub fn choose(methods: &[&[Class]], args: &[Argument]) -> Choice {
    if args.is_empty() {
        return match methods {
            _ if let Some(index) = methods.iter().position(|params| params.is_empty()) => {
                Choice::Method(index)
            }
            _ if methods.iter().any(|params| is_rest(params)) => {
                let mut rest = (0..methods.len()).filter(|&index| is_rest(methods[index]));
                match (rest.next(), rest.next()) {
                    (Some(index), None) => Choice::Method(index),
                    _ => Choice::Ambiguous,
                }
            }
            // A single parameter receives null.
            [[param]] if !param.is_primitive() => Choice::Method(0),
            [] | [_] => Choice::None,
            _ => Choice::Ambiguous,
        };
    }
    let accepts = |params: &[Class]| {
        if collects(params, args) {
            let (last, fixed) = params.split_last().unwrap_or((&Class::Object, &[]));
            let element = last.element().unwrap_or(Class::Object);
            let (given, rest) = args.split_at(fixed.len());
            return fixed
                .iter()
                .zip(given)
                .all(|(p, a)| is_assignable(*p, a.class))
                && rest.iter().all(|arg| is_assignable(element, arg.class));
        }
        params.len() == args.len()
            && params.iter().zip(args).enumerate().all(|(index, (p, a))| {
                is_assignable(*p, a.class) || (index + 1 == params.len() && converts(*p, a.class))
            })
    };
    if let [only] = methods {
        return if accepts(only) {
            Choice::Method(0)
        } else {
            Choice::None
        };
    }
    let mut closest = Vec::new();
    let mut shortest = u64::MAX;
    for (index, params) in methods.iter().enumerate() {
        if !accepts(params) {
            continue;
        }
        let distance = total_distance(params, args);
        if distance < shortest {
            closest.clear();
            shortest = distance;
        }
        if distance == shortest {
            closest.push(index);
        }
    }
    // Among equally close methods, one that accepts more than another loses. If two
    // accept each other, the first one does.
    let mut index = 0;
    while closest.len() > 1 && index < closest.len() {
        let wide = methods[closest[index]];
        let narrower = closest.iter().any(|&other| {
            let params = methods[other];
            let fits = |(wide, narrow): (&Class, &Class)| {
                wide == narrow || is_wider(*wide, narrow.boxed())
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

fn is_rest(params: &[Class]) -> bool {
    matches!(params, [only] if only.element().is_some())
}

/// Whether a parameter accepts all that another one does. Unlike for a call,
/// `Float` does not accept the numbers that lose digits.
fn is_wider(wide: Class, narrow: Class) -> bool {
    let is_lossy =
        wide.boxed() == Class::Float && matches!(narrow, Class::BigInteger | Class::BigDecimal);
    !is_lossy && methods::is_assignable(wide, Some(narrow))
}

fn is_assignable(param: Class, arg: Option<Class>) -> bool {
    match arg {
        // Groovy does not look at the interfaces of a primitive type.
        Some(arg) if arg.is_primitive() => {
            !param.is_interface() && methods::is_assignable(param, Some(arg.boxed()))
        }
        _ => methods::is_assignable(param, arg),
    }
}

/// Whether the last parameter takes an array of another class whose items fit.
fn converts(param: Class, arg: Option<Class>) -> bool {
    let items = param.element().zip(arg.and_then(Class::element));
    items.is_some_and(|(items, own)| is_assignable(items, Some(own)) || is_assignable(items, arg))
}

/// Whether the last parameter gets this array itself, or a copy, instead of an
/// array around it.
fn is_whole(param: Class, arg: Class) -> bool {
    let depth =
        |class: Class| std::iter::successors(class.element(), |inner| inner.element()).count();
    arg.element().is_some() && (param == Class::ObjectArray || depth(param) == depth(arg))
}

/// Whether an array for the last parameter collects the arguments from there
/// on.
pub fn collects(params: &[Class], args: &[Argument]) -> bool {
    params.last().is_some_and(|last| {
        last.element().is_some()
            && args.len() + 1 >= params.len()
            && match args.last().filter(|_| args.len() == params.len()) {
                Some(arg) => {
                    !is_assignable(*last, arg.class)
                        && !arg.class.is_some_and(|arg| is_whole(*last, arg))
                }
                None => true,
            }
    })
}

fn total_distance(params: &[Class], args: &[Argument]) -> u64 {
    let fixed = params.iter().zip(args);
    let converts = args.len() == params.len()
        && !is_assignable(params[args.len() - 1], args[args.len() - 1].class);
    if !collects(params, args) && !converts {
        return fixed.map(|(p, a)| distance(*p, *a)).sum();
    }
    let count = params.len() - 1;
    let element = params[count].element().unwrap_or(Class::Object);
    let rest = &args[count..];
    let penalty = 1 + rest.len() as u64;
    let fixed: u64 = fixed.take(count).map(|(p, a)| distance(*p, *a)).sum();
    let rest: u64 = rest.iter().map(|arg| distance(element, *arg)).sum();
    fixed + rest + (penalty << REST_SHIFT)
}

const PRIMITIVE_SHIFT: u32 = 21;
const OBJECT_SHIFT: u32 = 23;
const REST_SHIFT: u32 = 44;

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

fn distance(param: Class, arg: Argument) -> u64 {
    // The class of a script is one below `Script`.
    if arg.class == Some(param) && param != Class::Script {
        return 0;
    }
    let params = arg.params;
    let Some(arg) = arg.class else {
        return match param {
            _ if param.is_interface() => 2,
            Class::Object => 1,
            _ => (2 * superclasses_of_type(param)) << OBJECT_SHIFT,
        };
    };
    let is_closure = arg == Class::Closure && !arg.extends(param);
    if let Some(expected) = param.functional().filter(|_| is_closure) {
        // The closure should have as many parameters as the abstract method.
        let steps = match params {
            Some(count) if count == expected => 7,
            None if expected <= 1 => 7,
            None => 8,
            Some(_) => 10,
        };
        return (CLASSES.len() as u64 + 1 + steps) << OBJECT_SHIFT;
    }
    if param.is_interface() {
        return interface_distance(arg, param);
    }
    if arg.is_primitive() && param == arg.boxed() {
        return 1 << PRIMITIVE_SHIFT;
    }
    if let Some((_, row)) = DISTANCES.iter().find(|(class, _)| *class == arg.boxed())
        && let Some(column) = CLASSES.iter().position(|class| *class == param)
    {
        return row[column] << PRIMITIVE_SHIFT;
    }
    let steps = match (arg, param) {
        (Class::GStringImpl, Class::String) => 3 + 2,
        (_, Class::Object) if arg.element().is_some() => 3 + 4,
        // For Java, every array is right below `Object`.
        _ if arg.element().is_some() && param.element().is_some() => 2 * 3,
        _ if arg.element().is_some() => 2 * 3 + 4,
        _ => 3 * (superclasses(arg) - superclasses_of_type(param)),
    };
    (CLASSES.len() as u64 + 1 + steps) << OBJECT_SHIFT
}

/// The same for a class whose interfaces are known exactly.
fn longest_way(class: Class, interface: Class) -> Option<u64> {
    if class == interface {
        return Some(0);
    }
    let interfaces = class.interfaces().iter();
    let direct = interfaces.filter_map(|above| Some(longest_way(*above, interface)? + 1));
    let above = class.superclass();
    let inherited = above.and_then(|above| Some(longest_way(above, interface)? + 1));
    direct.chain(inherited).max()
}

/// The length of the longest way from a class to an interface that it implements.
fn interface_distance(class: Class, interface: Class) -> u64 {
    use Class::{
        ArrayList, ArraysList, CharSequence, Collection, EmptyRange, EntrySet, GStringImpl,
        GroupList, HashEntrySet, HashKeySet, HashMap, HashSet, HashValues, IntRange, Iterable,
        KeySet, LinkedHashMap, LinkedHashSet, List, Map, MapEntry, NumberRange, ObjectRange, Range,
        Set, StringBuffer, StringBuilder, SubList, TreeEntrySet, TreeKeySet, TreeMap, TreeSet,
        TreeValues, Tuple2, UnmodifiableList, Values,
    };
    if interface.is_serializable()
        && let Some(steps) = class.serializable()
    {
        return steps;
    }
    if interface.is_groovy_object()
        && let Some(steps) = class.groovy_object()
    {
        return steps;
    }
    if let Class::Defined(_) = class {
        return longest_way(class, interface).unwrap_or(1);
    }
    match (class, interface) {
        (
            ArrayList | GroupList | ArraysList | UnmodifiableList | Tuple2 | SubList | IntRange
            | NumberRange | ObjectRange | EmptyRange,
            _,
        ) => match interface {
            Iterable => 5,
            Collection => 4,
            List => 2,
            _ => 1,
        },
        (LinkedHashSet, Iterable) => 5,
        (LinkedHashSet, Collection) => 4,
        (LinkedHashSet, Set) => 3,
        (HashSet | KeySet | EntrySet, Iterable) => 4,
        (HashSet | KeySet | EntrySet, Collection) => 3,
        (HashSet | KeySet | EntrySet, Set) => 2,
        (HashKeySet | HashEntrySet | TreeEntrySet, Iterable) => 4,
        (HashKeySet | HashEntrySet | TreeEntrySet, Collection) => 3,
        (HashKeySet | HashEntrySet | TreeEntrySet, Set) => 2,
        (TreeSet | TreeKeySet, Iterable) => 6,
        (TreeSet | TreeKeySet, Collection) => 5,
        (TreeSet | TreeKeySet, Set) => 4,
        (Values | HashValues | TreeValues, Iterable) => 3,
        (Values | HashValues | TreeValues, _) => 2,
        (LinkedHashMap, Map) => 3,
        (HashMap, Map) => 2,
        (TreeMap, Map) => 4,
        (MapEntry, _) | (GStringImpl, _) => 2,
        (StringBuffer | StringBuilder, CharSequence) => 2,
        (_, Range) => 1,
        (Class::LocalDate | Class::LocalDateTime | Class::ZonedDateTime, Class::Comparable) => 2,
        (_, Class::Comparable) if class.is_enum() => 2,
        (Class::Closure, _) if interface.name() == "java.util.concurrent.Callable" => 3,
        (Class::Closure, _) => 2,
        _ => 1,
    }
}

/// The same for the type of a parameter, which can be `Closure` or `Script`
/// itself.
fn superclasses_of_type(class: Class) -> u64 {
    superclasses(class) - u64::from(matches!(class, Class::Closure | Class::Script))
}

/// How many classes are above the class of a value.
fn superclasses(class: Class) -> u64 {
    match class.boxed() {
        Class::Object => 0,
        // Between these and Object is `GroovyObjectSupport`.
        Class::GStringImpl | Class::ArrayList | Class::SubList | Class::LinkedHashMap => 3,
        Class::HashSet | Class::KeySet | Class::EntrySet => 3,
        Class::HashKeySet | Class::HashEntrySet => 3,
        Class::TreeSet | Class::TreeKeySet | Class::TreeEntrySet => 3,
        Class::HashValues | Class::TreeValues => 2,
        Class::IntRange | Class::NumberRange | Class::ObjectRange | Class::EmptyRange => 3,
        Class::LinkedHashSet => 4,
        Class::GString | Class::HashMap | Class::TreeMap | Class::Values | Class::MapEntry => 2,
        Class::StringBuffer | Class::StringBuilder => 2,
        Class::ZoneInfo | Class::DateFormat | Class::ZoneRegion | Class::ZoneOffset => 2,
        Class::GregorianCalendar => 2,
        Class::SimpleDateFormat => 3,
        // Every closure and script has a class of its own.
        Class::Closure | Class::Script => 3,
        class if class.is_number() && class != Class::Number => 2,
        class if class.element().is_some() => 1,
        Class::Defined(_) => 1 + class.superclass().map_or(0, superclasses),
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn method(methods: &[&[Class]], args: &[Option<Class>]) -> usize {
        let args: Vec<_> = args.iter().map(|class| (*class).into()).collect();
        match choose(methods, &args) {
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
    fn breaks_ties_for_null() {
        use Class::{BigDecimal, BigInteger, Double, Float, Integer};
        assert_eq!(method(&[&[BigDecimal], &[Float]], &[None]), 1);
        assert_eq!(method(&[&[Double], &[BigDecimal]], &[None]), 1);
        assert_eq!(method(&[&[BigDecimal], &[Double]], &[None]), 1);
        let methods: &[&[Class]] = &[&[Float], &[BigInteger]];
        assert_eq!(choose(methods, &[None.into()]), Choice::Ambiguous);
        assert_eq!(method(&[&[Integer], &[BigInteger]], &[None]), 1);
    }

    #[test]
    fn reports_ties() {
        use Class::{Integer, Object, PrimitiveInt};
        let methods: &[&[Class]] = &[&[Object, PrimitiveInt], &[PrimitiveInt, Object]];
        let args = [Some(Integer).into(), Some(Integer).into()];
        assert_eq!(choose(methods, &args), Choice::Ambiguous);
    }

    #[test]
    fn a_missing_argument_is_null() {
        assert_eq!(choose(&[&[Class::Object]], &[]), Choice::Method(0));
        assert_eq!(choose(&[&[Class::PrimitiveInt]], &[]), Choice::None);
        assert_eq!(choose(&[&[Class::Object], &[]], &[]), Choice::Method(1));
    }
}
