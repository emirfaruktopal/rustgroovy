//! What methods and properties Apache Groovy has.
//!
//! This tells a method that this implementation lacks apart from one that does
//! not exist, and finds the suggestions in the message for the latter.
//!
//! The ranking follows `org.codehaus.groovy.runtime.MethodRankHelper` from
//! Apache Groovy, see the NOTICE file.

use std::collections::HashMap;
use std::sync::{LazyLock, OnceLock};

use crate::fault::PROXY_CLASS;
use crate::format::write_limited;
use crate::{Class, Fault, Heap, Host, Result, TextBuilder, Value, class_name, items_of};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature<'a> {
    pub name: &'a str,
    /// The full names of the parameter types.
    pub params: Vec<&'a str>,
}

#[derive(Debug, Default)]
struct Members {
    properties: Vec<&'static str>,
    /// Methods of the class itself.
    own: Vec<Signature<'static>>,
    /// Methods that Groovy adds.
    added: Vec<Signature<'static>>,
    /// Methods that can be called but that Groovy never suggests.
    hidden: Vec<Signature<'static>>,
    /// All of these by name, collected when the first name is looked up.
    named: OnceLock<HashMap<&'static str, Vec<&'static Signature<'static>>>>,
}

impl Members {
    fn named(&'static self, name: &str) -> &'static [&'static Signature<'static>] {
        let named = self.named.get_or_init(|| {
            let mut named: HashMap<_, Vec<_>> = HashMap::new();
            for method in self.own.iter().chain(&self.added).chain(&self.hidden) {
                named.entry(method.name).or_default().push(method);
            }
            named
        });
        named.get(name).map_or(&[], Vec::as_slice)
    }
}

static MEMBERS: LazyLock<HashMap<&'static str, Members>> =
    LazyLock::new(|| read(include_str!("../data/methods.txt")));

fn read(text: &'static str) -> HashMap<&'static str, Members> {
    let mut classes: HashMap<&str, Members> = HashMap::new();
    let mut class = "";
    let mut part = "";
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("# ") {
            class = name;
            part = "";
            continue;
        }
        let members = classes.entry(class).or_default();
        if let Some(names) = line.strip_prefix("@ ") {
            members.properties = names.split(' ').collect();
        } else if matches!(line, "-" | "+") {
            part = line;
        } else if let Some((name, params)) = line.split_once('(') {
            let params = params.trim_end_matches(')').split(',');
            let params = params.filter(|param| !param.is_empty()).collect();
            let list = match part {
                "-" => &mut members.added,
                "+" => &mut members.hidden,
                _ => &mut members.own,
            };
            list.push(Signature { name, params });
        }
    }
    classes
}

/// The members of classes by name, each with its numbers of parameters. That of
/// a field is empty.
type Listed = HashMap<&'static str, HashMap<&'static str, Vec<&'static str>>>;

/// The static members of a library class with this name, as `statics.txt`
/// describes them.
fn statics(class: Class, name: &str) -> &'static [&'static str] {
    static STATICS: LazyLock<Listed> =
        LazyLock::new(|| listed(include_str!("../data/statics.txt")));
    find_listed(&STATICS, class, name)
}

/// The methods of a library class with this name that `shared.txt` lists.
fn shared_methods(class: Class, name: &str) -> &'static [&'static str] {
    static SHARED: LazyLock<Listed> = LazyLock::new(|| listed(include_str!("../data/shared.txt")));
    find_listed(&SHARED, class, name)
}

fn find_listed(listed: &'static Listed, class: Class, name: &str) -> &'static [&'static str] {
    let members = listed.get(class.name());
    let found = members.and_then(|members| members.get(name));
    found.map_or(&[], Vec::as_slice)
}

fn listed(file: &'static str) -> Listed {
    let mut classes = Listed::new();
    for (class, members) in file.lines().filter_map(|line| line.split_once(' ')) {
        let named = classes.entry(class).or_default();
        for member in members.split(' ') {
            let (name, params) = member.split_once('/').unwrap_or((member, ""));
            named.entry(name).or_default().push(params);
        }
    }
    classes
}

/// Whether a library class has a static field with this name.
pub fn static_member(class: Class, name: &str) -> bool {
    statics(class, name).contains(&"")
}

/// Whether a library class has a static method with this name that could take
/// this many arguments.
pub fn static_method(class: Class, name: &str, args: usize) -> bool {
    let mut methods = statics(class, name).iter();
    methods.any(|params| match params.strip_suffix('+') {
        Some(least) => least.parse().is_ok_and(|least: usize| args >= least),
        None => params.parse() == Ok(args),
    })
}

/// The members of a class, or those that it inherits from a library.
fn members(class: Class) -> Option<&'static Members> {
    let found = MEMBERS.get(class.name());
    if found.is_some() && class.index().is_none() {
        return found;
    }
    let above = class.definition()?.superclass?;
    members(above)
}

/// The members of a class with those of the library interfaces that a script
/// class implements, or nothing if they are not known.
fn all_members(class: Class) -> Vec<&'static Members> {
    fn add(class: Class, found: &mut Vec<&'static Members>) {
        for interface in class.interfaces() {
            let members = MEMBERS.get(interface.name());
            if let Some(members) = members.filter(|_| interface.index().is_none()) {
                found.push(members);
            }
            add(*interface, found);
        }
        if let Some(above) = class.superclass() {
            add(above, found);
        }
    }
    let mut found: Vec<_> = members(class).into_iter().collect();
    if class.definition().is_some() && class.element().is_none() && !found.is_empty() {
        add(class, &mut found);
    }
    found
}

fn script_members() -> &'static Members {
    static SCRIPT: LazyLock<&Members> =
        LazyLock::new(|| members(Class::Script).expect("methods.txt has the methods of scripts"));
    *SCRIPT
}

/// Whether Groovy has a property with this name on values of this class.
pub fn has_property(class: Class, name: &str) -> bool {
    let members = all_members(class);
    let mut members = members.iter();
    members.len() == 0
        || members.any(|members| members.properties.contains(&name) || has_getter(members, name))
}

/// Whether a method that Groovy adds makes a property, such as `getChars()`
/// or `isWeekend()`.
fn has_getter(members: &Members, name: &str) -> bool {
    members.added.iter().any(|method| {
        let getter = method.name.strip_prefix("get");
        let getter = getter.or_else(|| method.name.strip_prefix("is"));
        let mut letters = getter.unwrap_or("").chars();
        let first = letters.next().map(|letter| letter.to_ascii_lowercase());
        let property = first.into_iter().chain(letters);
        method.params.is_empty() && first.is_some() && property.eq(name.chars())
    })
}

/// Whether Groovy has a property with this name on every script.
pub fn script_has_property(name: &str) -> bool {
    script_members().properties.contains(&name) || name == "metaClass"
}

/// Whether Groovy has a method with this name on every script.
pub fn script_has_method(name: &str) -> bool {
    !script_members().named(name).is_empty()
}

/// The fault for calling a method that is not implemented: an exception if
/// Groovy does not have it either.
pub fn missing_method(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Box<Fault> {
    let heap = host.heap();
    let Some(class) = receiver.class(heap) else {
        // Null has the methods that Groovy adds to everything.
        let classes = classes(heap, args);
        let mut added = script_members().added.iter();
        if matches!(
            name,
            "getClass" | "is" | "iterator" | "clone" | "getProperty"
        ) || added.any(|method| method.name == name && accepts(&method.params, &classes))
        {
            return Fault::unsupported(format!("the method {name}() of null"));
        }
        return Fault::null_pointer(format!("Cannot invoke method {name}() on null object"));
    };
    // A GString passes calls on to its String.
    let class = if class == Class::GStringImpl {
        if accepts_call(class, heap, name, args) {
            return not_implemented(class, name);
        }
        Class::String
    } else {
        class
    };
    // These are not in `methods.txt`.
    let of_table = class.element().is_some_and(Class::is_primitive_array)
        && matches!(name, "column" | "eachColumn" | "transpose" | "transposing");
    if members(class).is_none() || of_table || accepts_call(class, heap, name, args) {
        return not_implemented(class, name);
    }
    // Groovy also tries the items of a list as the arguments.
    if let [list] = args
        && list.is(heap, Class::List)
    {
        let items = match items_of(host, *list) {
            Ok(items) => items,
            Err(fault) => return fault,
        };
        // Operators of numbers do something with any number of items.
        let bits = matches!(
            name,
            "and" | "or" | "xor" | "leftShift" | "rightShift" | "rightShiftUnsigned"
        );
        let bits = bits && items.len() > 1 && receiver.is(host.heap(), Class::Number);
        if bits || accepts_call(class, host.heap(), name, &items) {
            return Fault::unsupported("a list as the arguments of a method");
        }
    }
    let shown = match class {
        Class::String => class.name().to_owned(),
        _ => class_name(host, receiver),
    };
    no_such_method(host, &shown, (class, &[]), name, args)
}

fn not_implemented(class: Class, name: &str) -> Box<Fault> {
    Fault::unsupported(format!("the method {}.{name}()", class.simple_name()))
}

/// The same as [`missing_method`] for a call without a receiver. `own` lists
/// the methods that the script declares.
pub fn missing_function(
    host: &mut dyn Host,
    script: &str,
    own: &[Signature<'_>],
    name: &str,
    args: &[Value],
) -> Box<Fault> {
    if accepts_call(Class::Script, host.heap(), name, args) {
        return Fault::unsupported(format!("the method {name}() of scripts"));
    }
    let mut own = own.to_vec();
    own.sort_by_key(|method| method.name);
    no_such_method(host, script, (Class::Script, &own), name, args)
}

fn no_such_method(
    host: &mut dyn Host,
    shown_class: &str,
    members: (Class, &[Signature<'_>]),
    name: &str,
    args: &[Value],
) -> Box<Fault> {
    no_signature(host, "method", shown_class, members, name, args)
}

/// The fault for a method that objects of a script class do not have, or the
/// class itself if it is called on that. `own` lists the methods of the class
/// and those that it inherits from other classes of the script.
pub fn missing_in_class(
    host: &mut dyn Host,
    class: Class,
    is_static: bool,
    own: &[Signature<'_>],
    name: &str,
    args: &[Value],
) -> Box<Fault> {
    if !is_static && accepts_call(class, host.heap(), name, args) {
        return not_implemented(class, name);
    }
    let kind = if is_static { "static method" } else { "method" };
    no_signature(host, kind, class.name(), (class, own), name, args)
}

fn no_signature(
    host: &mut dyn Host,
    kind: &str,
    shown_class: &str,
    (class, own): (Class, &[Signature<'_>]),
    name: &str,
    args: &[Value],
) -> Box<Fault> {
    if args.iter().any(|arg| arg.as_proxy(host.heap()).is_some()) {
        return Fault::unsupported(PROXY_CLASS);
    }
    let values = match value_list(host, args) {
        Ok(values) => values,
        Err(fault) => return fault,
    };
    // Every closure has a class of its own, which no method expects.
    let classes: Vec<_> = args.iter().map(|arg| class_name(host, *arg)).collect();
    let message = format!(
        "No signature of {kind}: {name} for class: {shown_class} is applicable for argument \
         types: ({}) values: {}{}",
        type_list(host, args),
        values,
        suggestions(class, own, name, &classes),
    );
    Fault::exception("groovy.lang.MissingMethodException", message)
}

fn classes(heap: &Heap, args: &[Value]) -> Vec<Option<Class>> {
    args.iter().map(|arg| arg.class(heap)).collect()
}

/// Whether Groovy has a method for a call on a value.
pub fn has_method(heap: &Heap, receiver: Value, name: &str, args: &[Value]) -> bool {
    receiver
        .class(heap)
        .is_some_and(|class| members(class).is_none() || accepts_call(class, heap, name, args))
}

/// Whether Groovy has a method for a call that takes the argument at `index`
/// for an object of an interface.
pub fn takes_interface(
    heap: &Heap,
    receiver: Value,
    name: &str,
    args: &[Value],
    index: usize,
) -> bool {
    let Some(class) = receiver.class(heap) else {
        return false;
    };
    let args = classes(heap, args);
    let members = all_members(class);
    let mut methods = members.into_iter().flat_map(|members| members.named(name));
    methods.any(|method| {
        accepts(&method.params, &args)
            && method
                .params
                .get(index)
                .and_then(|param| class_of(param))
                .is_some_and(Class::is_interface)
    })
}

/// The name of a property as a part of the names of its methods, such as
/// `Name` in `getName`. Java keeps `aB` as it is, which gives `getaB`.
pub fn capitalized(name: &str) -> String {
    let mut letters = name.chars();
    match letters.next() {
        Some(_) if letters.clone().next().is_some_and(char::is_uppercase) => name.to_owned(),
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => String::new(),
    }
}

/// The property that a getter reads, by the rules of `java.beans.Introspector`.
pub fn decapitalized(name: &str) -> String {
    let mut letters = name.chars();
    match (letters.next(), letters.next()) {
        (Some(first), Some(second)) if first.is_uppercase() && second.is_uppercase() => {
            name.to_owned()
        }
        (Some(first), _) => first.to_lowercase().chain(name.chars().skip(1)).collect(),
        (None, _) => String::new(),
    }
}

/// The property that Groovy reads for a name with a capital letter, such as
/// `name` for `Name`, if there is none with the name itself.
pub fn other_spelling(name: &str) -> Option<String> {
    if !name.starts_with(char::is_uppercase) {
        return None;
    }
    let other = decapitalized(name);
    (other != name && !matches!(&*other, "class" | "metaClass")).then_some(other)
}

/// Whether Groovy adds a method for a call on a value, which its class does not
/// have in Java.
pub fn adds_method(heap: &Heap, receiver: Value, name: &str, args: &[Value]) -> bool {
    let args = classes(heap, args);
    added_methods(heap, receiver)
        .any(|method| method.name == name && accepts(&method.params, &args))
}

fn added_methods(
    heap: &Heap,
    receiver: Value,
) -> impl Iterator<Item = &'static Signature<'static>> {
    let members = receiver.class(heap).map(all_members).unwrap_or_default();
    members
        .into_iter()
        .flat_map(|members| members.added.iter().chain(&members.hidden))
}

/// The parameter types of the methods that Groovy adds and that accept a call,
/// or `None` if one of them is not known here.
pub fn added_overloads(
    heap: &Heap,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Option<Vec<Vec<Class>>> {
    let args = classes(heap, args);
    added_methods(heap, receiver)
        .filter(|method| method.name == name && accepts(&method.params, &args))
        .map(|method| method.params.iter().map(|param| class_of(param)).collect())
        .collect()
}

/// Whether any class of a library has a method with this name.
pub fn is_library_name(name: &str) -> bool {
    let is_static = |member: &str| member.split('/').next() == Some(name);
    MEMBERS.values().any(|members| {
        let methods = members.own.iter().chain(&members.added);
        let mut methods = methods.chain(&members.hidden);
        methods.any(|method| method.name == name)
    }) || include_str!("../data/statics.txt")
        .split([' ', '\n'])
        .any(is_static)
}

/// Whether a class has a method with this name from a library.
pub fn has_library_method(class: Class, name: &str) -> bool {
    let mut members = all_members(class).into_iter();
    members.any(|members| !members.named(name).is_empty())
}

/// The parameter types of the methods with this name that a library class has
/// for its objects.
fn object_methods(class: Class, name: &str) -> impl Iterator<Item = &'static [&'static str]> {
    let members = all_members(class).into_iter();
    members
        .flat_map(move |members| members.named(name))
        .map(|method| &method.params[..])
        .filter(move |params| !static_method(class, name, params.len()))
        .chain(demanded_methods(class, name))
}

/// The parameter types of the methods with this name that a library interface
/// demands.
fn demanded_methods(class: Class, name: &str) -> impl Iterator<Item = &'static [&'static str]> {
    let definition = class.definition().filter(|_| class.is_interface());
    let library = definition.filter(|definition| definition.index.is_none());
    let methods = library.into_iter().flat_map(|library| &library.members);
    methods
        .filter(move |(own, _)| *own == name)
        .map(|(_, params)| &params[..])
}

/// Whether objects of all classes below a library class use the method with
/// this name and number of parameters that Groovy finds for the class itself,
/// as `shared.txt` tells.
pub fn is_shared_method(class: Class, name: &str, args: usize) -> bool {
    let mut methods = shared_methods(class, name).iter();
    methods.any(|params| params.parse() == Ok(args))
}

/// Whether a library class has a method for a call in Java, where a subclass
/// can replace it.
pub fn is_virtual(class: Class, heap: &Heap, name: &str, args: &[Value]) -> bool {
    let args = classes(heap, args);
    let own = members(class).into_iter().flat_map(|members| &members.own);
    own.filter(|method| method.name == name)
        .map(|method| &method.params[..])
        .chain(demanded_methods(class, name))
        .any(|params| accepts(params, &args))
}

/// Whether the methods of a class from a library are known here.
fn is_known(class: Class) -> bool {
    !class.is_java() && members(class).is_some()
}

/// Whether objects of a class have a method with this name from a library, or
/// might have one.
pub fn has_object_method(class: Class, name: &str) -> bool {
    !is_known(class) || object_methods(class, name).next().is_some()
}

/// Whether `Class.&name` can call a method from a library for an object of the
/// class and these arguments.
pub fn accepts_object(class: Class, heap: &Heap, name: &str, args: &[Value]) -> bool {
    let args = classes(heap, args);
    !is_known(class) || object_methods(class, name).any(|params| accepts(params, &args))
}

/// Whether a library class has a method with this name and no parameters.
pub fn has_method_without_params(class: Class, name: &str) -> bool {
    let members = all_members(class);
    let mut methods = members.into_iter().flat_map(|members| members.named(name));
    methods.any(|method| method.params.is_empty())
}

/// The parameter types of the methods of a library class that accept a call,
/// or `None` if one of them is not known here.
pub fn library_overloads(
    class: Class,
    heap: &Heap,
    name: &str,
    args: &[Value],
) -> Option<Vec<Vec<Class>>> {
    let args = classes(heap, args);
    let members = all_members(class);
    let methods = members.into_iter().flat_map(|members| members.named(name));
    let accepting = methods.filter(|method| accepts(&method.params, &args));
    accepting
        .map(|method| {
            let params = method.params.iter();
            params.map(|param| class_of(param)).collect()
        })
        .collect()
}

/// The most arguments that `receiver.&name` takes for a method of a library.
pub fn method_params(heap: &Heap, receiver: Value, name: &str) -> usize {
    let (class, is_class) = match receiver {
        Value::Class(class) => (Some(class), true),
        _ => (receiver.class(heap), false),
    };
    let Some(class) = class else {
        return 0;
    };
    if !is_class {
        let members = members(class).map_or(&[][..], |members| members.named(name));
        let counts = members.iter().map(|method| method.params.len());
        return counts.max().unwrap_or(0);
    }
    let objects = object_methods(class, name).map(|params| params.len() + 1);
    let known = objects.max().unwrap_or(0);
    let shared = shared_methods(class, name).iter().map(|params| (params, 1));
    let listed = statics(class, name).iter().map(|params| (params, 0));
    let counts = listed.chain(shared).filter_map(|(params, object)| {
        let least = params.strip_suffix('+');
        let count: usize = least.unwrap_or(params).parse().ok()?;
        Some(count + usize::from(least.is_some()) + object)
    });
    counts.max().unwrap_or(0).max(known)
}

/// The same as [`missing_method`] for calling a closure whose parameter types
/// do not fit.
pub fn missing_call(
    host: &mut dyn Host,
    closure: Value,
    own: &[Signature<'_>],
    name: &str,
    args: &[Value],
) -> Box<Fault> {
    let shown = class_name(host, closure);
    no_such_method(host, &shown, (Class::Closure, own), name, args)
}

/// Whether a script's built-in methods accept a call.
pub fn script_accepts_call(heap: &Heap, name: &str, args: &[Value]) -> bool {
    accepts_call(Class::Script, heap, name, args)
}

/// Whether Groovy finds a method for a call.
fn accepts_call(class: Class, heap: &Heap, name: &str, args: &[Value]) -> bool {
    let args = classes(heap, args);
    let mut members = all_members(class);
    if class == Class::iterator() {
        // What every object has is not in the section of an interface.
        members.extend(MEMBERS.get(Class::Object.name()));
    }
    let mut methods = members.into_iter().flat_map(|members| members.named(name));
    !is_hidden(class, name) && methods.any(|method| accepts(&method.params, &args))
}

/// Whether a class lacks a method that `methods.txt` has for all classes of
/// scripts. Those of records do not have the methods of `GroovyObject`.
fn is_hidden(class: Class, name: &str) -> bool {
    class.definition().is_some_and(|class| class.is_record)
        && matches!(name, "getProperty" | "setProperty")
}

fn accepts(params: &[&str], args: &[Option<Class>]) -> bool {
    if let ([], [_, last]) = (args, params)
        && last.starts_with('[')
    {
        // Groovy fails in other ways when only the array is left.
        return true;
    }
    if args.is_empty() && params.len() == 1 {
        // Groovy passes null for a single parameter.
        return class_of(params[0]).is_none_or(|class| !class.is_primitive());
    }
    let matches = |param: &str, arg: &Option<Class>| match class_of(param) {
        // With a class path, Java has more classes of `java.time` than exist here.
        _ if param.starts_with("java.time.") && arg.is_some_and(Class::is_java) => true,
        Some(param) => is_assignable(param, *arg),
        None => match (param.strip_prefix("java.time."), arg) {
            (_, None) => true,
            (Some(param), _) => is_time_argument(param, *arg),
            (_, Some(arg)) if param.starts_with("java.util.function.") => *arg == Class::Closure,
            _ => !is_unrelated(param),
        },
    };
    let Some((last, fixed)) = params.split_last() else {
        return args.is_empty();
    };
    if let Some(element) = last.strip_prefix("[L").and_then(|e| e.strip_suffix(';'))
        && args.len() >= fixed.len()
    {
        let (args, rest) = args.split_at(fixed.len());
        return fixed.iter().zip(args).all(|(p, a)| matches(p, a))
            && rest.iter().all(|arg| matches(element, arg));
    }
    if let Some(element) = last.strip_prefix('[')
        && element.len() == 1
        && args.len() > fixed.len()
    {
        // An array of numbers also takes single ones.
        let (args, rest) = args.split_at(fixed.len());
        return fixed.iter().zip(args).all(|(p, a)| matches(p, a))
            && (rest.iter().flatten().all(|arg| arg.is_number())
                || (rest.len() == 1 && matches(last, &rest[0])));
    }
    params.len() == args.len() && params.iter().zip(args).all(|(p, a)| matches(p, a))
}

/// The class behind the name of a parameter type.
fn class_of(param: &str) -> Option<Class> {
    if param.starts_with('[') {
        let elements = [
            Class::PrimitiveInt,
            Class::PrimitiveLong,
            Class::PrimitiveDouble,
            Class::PrimitiveByte,
            Class::PrimitiveChar,
            Class::PrimitiveShort,
            Class::PrimitiveFloat,
            Class::PrimitiveBoolean,
            Class::Object,
        ];
        let mut arrays = elements.iter().filter_map(|class| class.array_of());
        return arrays.find(|array| array.name() == param);
    }
    Class::named(param).or_else(|| Class::find(param).filter(|class| class.is_primitive()))
}

/// Whether a parameter with this interface or class of `java.time` accepts an
/// argument. Closures count as any interface with a single method.
fn is_time_argument(param: &str, arg: Option<Class>) -> bool {
    use Class::{
        ChronoUnit, Closure, DayOfWeek, Duration, Instant, LocalDate, LocalDateTime, LocalTime,
        Month, OffsetDateTime, Period, ZoneOffset, ZonedDateTime,
    };
    let Some(arg) = arg else {
        return true;
    };
    match param {
        "chrono.ChronoLocalDate" => arg == LocalDate,
        "chrono.ChronoLocalDateTime" => arg == LocalDateTime,
        "chrono.ChronoZonedDateTime" => arg == ZonedDateTime,
        "chrono.ChronoPeriod" => arg == Period,
        "temporal.Temporal" => matches!(
            arg,
            LocalDate | LocalTime | LocalDateTime | Instant | ZonedDateTime | OffsetDateTime
        ),
        "temporal.TemporalAccessor" => {
            is_time_argument("temporal.Temporal", Some(arg))
                || matches!(arg, DayOfWeek | Month | ZoneOffset)
        }
        "temporal.TemporalAdjuster" => {
            arg == Closure
                || arg != ZonedDateTime && is_time_argument("temporal.TemporalAccessor", Some(arg))
        }
        "temporal.TemporalAmount" => matches!(arg, Duration | Period),
        "temporal.TemporalQuery" => arg == Closure,
        "temporal.TemporalUnit" => arg == ChronoUnit,
        _ => false,
    }
}

/// Whether no value that exists here can be an argument of this type. Closures
/// also count as any interface with a single method.
fn is_unrelated(param: &str) -> bool {
    const UNRELATED: &[&str] = &[
        "java.io.File",
        "java.io.InputStream",
        "java.io.OutputStream",
        "java.io.PrintWriter",
        "java.io.Reader",
        "java.io.Writer",
        "java.math.MathContext",
        "java.net.URL",
        "java.nio.charset.Charset",
        "java.nio.file.Path",
        "java.util.Random",
        "java.lang.reflect.Method",
        "java.lang.StackTraceElement",
        "groovy.lang.MetaClass",
        "groovy.lang.MetaMethod",
        "groovy.lang.Binding",
    ];
    UNRELATED.contains(&param)
}

/// Whether a method with a parameter of type `param` accepts an argument.
/// `None` stands for `null`.
pub fn is_assignable(param: Class, arg: Option<Class>) -> bool {
    use Class::{
        BigDecimal, BigInteger, Byte, Double, Float, GString, GStringImpl, Integer, Long, Short,
        String,
    };
    let Some(arg) = arg else {
        return !param.is_primitive();
    };
    let small = matches!(arg, Byte | Short | Integer);
    match param.boxed() {
        Byte => arg == Byte,
        Short => matches!(arg, Byte | Short),
        Integer => small || arg == BigInteger,
        Long => small || arg == Long,
        BigInteger => small || matches!(arg, Long | BigInteger),
        Float => small || matches!(arg, Long | Float | BigInteger | BigDecimal),
        Double | BigDecimal => arg.is_number() && arg != Class::Number,
        String => matches!(arg, String | GString | GStringImpl),
        boxed => arg.extends(boxed) || (arg == Class::Closure && boxed.functional().is_some()),
    }
}

const MAX_SHOWN: usize = 80;

/// The packages whose classes are shown without their package.
const SHORTENED: [&str; 8] = [
    "java.lang",
    "java.util",
    "java.io",
    "java.net",
    "java.math",
    "java.time",
    "groovy.lang",
    "groovy.util",
];

/// The classes of arguments as Groovy's messages show them.
pub fn type_list(host: &dyn Host, args: &[Value]) -> String {
    let mut plain = String::new();
    let mut short = String::new();
    for (index, arg) in args.iter().enumerate() {
        // These and arrays are shown in full.
        let full = class_name(host, *arg);
        let name = match arg.class(host.heap()) {
            Some(
                Class::GStringImpl | Class::RoundingMode | Class::ObjectArray | Class::StringArray,
            )
            | None => &full,
            Some(_) => match full.rsplit_once('.') {
                // The simple name of a nested class has no outer class.
                Some((package, name)) if SHORTENED.contains(&package) => {
                    name.rsplit_once('$').map_or(name, |(_, nested)| nested)
                }
                _ => &full,
            },
        };
        let separator = if index > 0 { ", " } else { "" };
        if plain.len() < MAX_SHOWN {
            plain += separator;
            plain += name;
        } else if !plain.ends_with('.') {
            plain += "...";
        }
        if short.len() >= MAX_SHOWN {
            short += "...";
            break;
        }
        short += separator;
        let mut parts = name.split('.').rev();
        let last = parts.next().unwrap_or(name);
        for part in parts.rev() {
            short += &part[..1];
            short.push('.');
        }
        short += last;
    }
    if plain.len() <= MAX_SHOWN {
        plain
    } else {
        short
    }
}

fn value_list(host: &mut dyn Host, args: &[Value]) -> Result<String> {
    let mut out = TextBuilder::new();
    out.push_str("[");
    for (index, arg) in args.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        if out.len() > MAX_SHOWN {
            out.push_str("...");
            break;
        }
        let limit = MAX_SHOWN.saturating_sub(out.len());
        write_limited(host, *arg, &mut out, limit)?;
    }
    out.push_str("]");
    Ok(out.finish().to_output())
}

/// The exception for a property that a value of this class does not have.
pub fn missing_property(class: Class, name: &str) -> Box<Fault> {
    no_such_property(class.name(), class, &[], name)
}

/// The exception for reading a property that only has a setter.
pub fn write_only_property(class: Class, name: &str) -> Box<Fault> {
    let class = class.name();
    let message = format!("Cannot get write-only property: {name} for class: {class}");
    Fault::exception("groovy.lang.MissingPropertyException", message)
}

/// The exception for setting a property that can only be read.
pub fn read_only_property(class: Class, name: &str) -> Box<Fault> {
    let class = class.name();
    let message = format!("Cannot set read-only property: {name} for class: {class}");
    Fault::exception("groovy.lang.ReadOnlyPropertyException", message)
}

/// The exception for a variable that does not exist. `own` lists the fields of
/// the script.
pub fn missing_variable(script: &str, own: &[&str], name: &str) -> Box<Fault> {
    no_such_property(script, Class::Script, own, name)
}

/// The exception for a property that objects of a script class do not have.
/// `own` lists those that they have.
pub fn missing_in_object(class: Class, own: &[&str], name: &str) -> Box<Fault> {
    no_such_property(class.name(), class, own, name)
}

fn no_such_property(shown_class: &str, class: Class, own: &[&str], name: &str) -> Box<Fault> {
    let mut message = format!("No such property: {name} for class: {shown_class}");
    if let Some(members) = members(class) {
        let mut ranked: Vec<_> = own
            .iter()
            .chain(&members.properties)
            .map(|property| (name_distance(name, property), *property))
            .filter(|(score, _)| (1..=MAX_PROPERTY_SCORE).contains(score))
            .collect();
        ranked.sort_by_key(|(score, _)| *score);
        ranked.truncate(MAX_PROPERTY_SUGGESTIONS);
        let names: Vec<_> = ranked.into_iter().map(|(_, property)| property).collect();
        if !names.is_empty() {
            message += "\nPossible solutions: ";
            message += &names.join(", ");
        }
    }
    Fault::exception("groovy.lang.MissingPropertyException", message)
}

const MAX_PROPERTY_SUGGESTIONS: usize = 5;
const MAX_PROPERTY_SCORE: u32 = 30;
const MAX_SUGGESTIONS: usize = 6;
const MAX_SCORE: u32 = 50;

fn suggestions(class: Class, own: &[Signature<'_>], name: &str, args: &[String]) -> String {
    let all = all_members(class);
    let Some(members) = all.first() else {
        return String::new();
    };
    let interfaces = all[1..].iter().flat_map(|members| &members.added);
    let methods = members
        .own
        .iter()
        .chain(own)
        .chain(&members.added)
        .chain(interfaces)
        .filter(|method| {
            own.iter().any(|own| own.name == method.name) || !is_hidden(class, method.name)
        });
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let mut ranked: Vec<_> = methods
        .map(|method| {
            let params: Vec<_> = method
                .params
                .iter()
                .map(|param| boxed_name(param))
                .collect();
            let score = name_distance(name, method.name) + type_distance(&args, &params);
            (score, method)
        })
        .filter(|(score, _)| *score <= MAX_SCORE)
        .collect();
    ranked.sort_by_key(|(score, _)| *score);
    ranked.truncate(MAX_SUGGESTIONS);
    if ranked.is_empty() {
        return String::new();
    }
    let shown: Vec<_> = ranked
        .iter()
        .map(|(_, method)| format!("{}({})", method.name, method.params.join(", ")))
        .collect();
    format!("\nPossible solutions: {}", shown.join(", "))
}

fn boxed_name(param: &str) -> &str {
    match class_of(param) {
        Some(class) if class.is_primitive() => class.boxed().name(),
        _ => param,
    }
}

/// The edit distance between two names. Mistakes in upper and lower case and
/// swapped letters count less.
fn name_distance(from: &str, to: &str) -> u32 {
    let from: Vec<char> = from.chars().collect();
    let to: Vec<char> = to.chars().collect();
    let same = |a: char, b: char| a.to_lowercase().eq(b.to_lowercase());
    let case = |a: char, b: char| {
        if a.is_lowercase() == b.is_lowercase() {
            0
        } else {
            5
        }
    };
    edit_distance(
        &from,
        &to,
        |&a, &b| {
            if a == b {
                0
            } else if case(a, b) > 0 && same(a, b) {
                5
            } else {
                10
            }
        },
        |[a1, a2], [b1, b2]| {
            (same(*a2, *b1) && same(*a1, *b2)).then(|| 5 + case(*a2, *b1) + case(*a1, *b2))
        },
    )
}

fn type_distance(args: &[&str], params: &[&str]) -> u32 {
    edit_distance(
        args,
        params,
        |a, b| if a == b { 0 } else { 10 },
        |[a1, a2], [b1, b2]| (a2 == b1 && a1 == b2).then_some(5),
    )
}

/// The cheapest way to turn `from` into `to`, where adding or removing an item
/// costs 10.
fn edit_distance<T>(
    from: &[T],
    to: &[T],
    replace: impl Fn(&T, &T) -> u32,
    swap: impl Fn([&T; 2], [&T; 2]) -> Option<u32>,
) -> u32 {
    // The original returns the length itself here, without multiplying it.
    if from.is_empty() || to.is_empty() {
        return (from.len() + to.len()) as u32;
    }
    let first: Vec<u32> = (0..=from.len() as u32).map(|i| i * 10).collect();
    let mut rows = vec![first];
    for (j, b) in to.iter().enumerate() {
        let mut row = vec![(j as u32 + 1) * 10];
        for (i, a) in from.iter().enumerate() {
            let mut best = (row[i] + 10)
                .min(rows[j][i + 1] + 10)
                .min(rows[j][i] + replace(a, b));
            if i > 0
                && j > 0
                && let Some(cost) = swap([&from[i - 1], a], [&to[j - 1], b])
            {
                best = best.min(rows[j - 1][i - 1] + cost);
            }
            row.push(best);
        }
        rows.push(row);
    }
    rows[to.len()][from.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::Plain;

    fn message(fault: &Fault) -> String {
        match fault {
            Fault::Exception { message, .. } => message.clone().expect("a message"),
            Fault::Unsupported(feature) => format!("unsupported: {feature}"),
            Fault::Located(diagnostic) => format!("{diagnostic:?}"),
            Fault::Thrown(value, _) => format!("thrown: {value:?}"),
        }
    }

    #[test]
    fn suggests_the_same_methods_as_groovy() {
        let host: &mut dyn Host = &mut Plain::default();
        let x = host.string("x");
        assert_eq!(
            message(&missing_method(host, x, "lenght", &[])),
            "No signature of method: lenght for class: java.lang.String is applicable for \
             argument types: () values: []\nPossible solutions: length(), next(), next(int), \
             lines(), concat(java.lang.String), repeat(int)"
        );
        let args = [Value::Integer(1)];
        assert_eq!(
            message(&missing_method(host, x, "toUpperCase", &args)),
            "No signature of method: toUpperCase for class: java.lang.String is applicable for \
             argument types: (Integer) values: [1]\nPossible solutions: toUpperCase(), \
             toUpperCase(java.util.Locale), toLowerCase(), toLowerCase(java.util.Locale)"
        );
        let own = [
            ("f", vec!["int"]),
            ("foo", vec!["java.lang.Object"]),
            ("fo", vec!["java.lang.String", "int"]),
            ("fooo", vec!["java.lang.Integer"]),
        ]
        .map(|(name, params)| Signature { name, params });
        assert_eq!(
            message(&missing_function(host, "Script1", &own, "fop", &args)),
            "No signature of method: fop for class: Script1 is applicable for argument types: \
             (Integer) values: [1]\nPossible solutions: f(int), \
             fo(java.lang.String, int), foo(java.lang.Object), fooo(java.lang.Integer), tap(groovy.lang.Closure), run()"
        );
    }

    #[test]
    fn shortens_long_argument_lists() {
        let host: &mut dyn Host = &mut Plain::default();
        let long = host.string("a".repeat(100));
        let args = [long, Value::Integer(2)];
        assert!(message(&missing_method(host, Value::Integer(5), "foo", &args)).contains(
            "types: (String, Integer) values: [aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\
             aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa, ...]"
        ));
        let args = [Value::Integer(1); 20];
        assert!(
            message(&missing_method(host, Value::Integer(5), "foo", &args)).contains(
                "(Integer, Integer, Integer, Integer, Integer, Integer, Integer, Integer, \
                 Integer, Integer...)"
            )
        );
    }

    #[test]
    fn methods_that_groovy_has_are_unsupported() {
        let host: &mut dyn Host = &mut Plain::default();
        let x = host.string("x");
        let fault = missing_method(host, x, "toUpperCase", &[]);
        assert_eq!(
            message(&fault),
            "unsupported: the method String.toUpperCase()"
        );
    }
}
