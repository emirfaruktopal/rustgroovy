//! Classes that are not built into [`Class`]: exceptions and interfaces of the
//! Java and Groovy libraries, and the classes of scripts.

use std::hash::{Hash, Hasher};
use std::sync::{LazyLock, Mutex, OnceLock, PoisonError};

use crate::Class;

/// What kind of class something is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs, reason = "the names say it all")]
pub enum ClassKind {
    Class,
    Abstract,
    Interface,
    Enum,
}

/// A class of a library or a script. Two of them are only equal if they are
/// the same one, even if they have the same name.
#[derive(Debug)]
pub struct Definition {
    /// The full name.
    pub name: String,
    /// The name without the classes and packages around it.
    pub simple_name: String,
    /// Which kind of class this is.
    pub kind: ClassKind,
    /// The class above this one. Interfaces have none.
    pub superclass: Option<Class>,
    /// The interfaces that it names.
    pub interfaces: Vec<Class>,
    /// The number of the class in its script, or `None` for a library.
    pub index: Option<usize>,
    /// Whether the class is in a JVM. Its objects are there too, and only have
    /// their number in the JVM as a field.
    pub is_java: bool,
    /// Whether the class is a record, whose objects are no `GroovyObject`.
    pub is_record: bool,
    /// For a library, the parameter types of the constructors, or of the
    /// methods that an interface demands, with their names.
    pub members: Vec<(&'static str, Vec<&'static str>)>,
    /// For an array, the class of its items.
    pub element: Option<Class>,
    /// If a closure can stand for objects of the class because it only has one
    /// abstract method, how many parameters that has.
    pub functional: OnceLock<usize>,
}

impl PartialEq for Definition {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Eq for Definition {}

impl Hash for Definition {
    fn hash<H: Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state);
    }
}

impl Definition {
    /// Adds a class. It stays until the program ends, like most classes in
    /// Java do.
    pub fn define(self) -> Class {
        Class::Defined(Box::leak(Box::new(self)))
    }
}

/// The classes of the libraries. Each one follows those that it extends.
static LIBRARY: LazyLock<Vec<Class>> = LazyLock::new(|| {
    let mut known: Vec<Class> = Vec::new();
    let mut lines: Vec<&str> = include_str!("../data/classes.txt").lines().collect();
    while !lines.is_empty() {
        let before = lines.len();
        lines.retain(|line| match read(line, &known) {
            Some(definition) => {
                known.push(definition.define());
                false
            }
            None => true,
        });
        assert!(lines.len() < before, "classes.txt names an unknown class");
    }
    known
});

/// The exceptions of the libraries.
pub fn library_exceptions() -> impl Iterator<Item = Class> {
    LIBRARY.iter().copied().filter(|class| class.is_throwable())
}

/// Reads a line of `classes.txt` if the classes above it are known.
fn read(line: &'static str, known: &[Class]) -> Option<Definition> {
    let mut parts = line.split(' ');
    let (kind, name, above) = (parts.next()?, parts.next()?, parts.next()?);
    let kind = match kind {
        "interface" => ClassKind::Interface,
        "abstract" => ClassKind::Abstract,
        _ => ClassKind::Class,
    };
    let above = above.split(',').filter(|name| *name != "-");
    let known = known.iter().chain(&[Class::Comparable]);
    let find = |name: &str| known.clone().copied().find(|class| class.name() == name);
    let above = above.map(find).collect::<Option<Vec<_>>>()?;
    let (interfaces, classes) = above.iter().partition(|class| class.is_interface());
    let classes: Vec<Class> = classes;
    let is_class = kind != ClassKind::Interface;
    let members = parts.filter_map(|part| {
        let (name, params) = part.strip_suffix(')')?.split_once('(')?;
        let params = params.split(',').filter(|param| !param.is_empty());
        Some((name, params.collect()))
    });
    let members: Vec<(&str, Vec<&str>)> = members.collect();
    let functional = match &members[..] {
        [(_, params)] if !is_class => OnceLock::from(params.len()),
        _ => OnceLock::new(),
    };
    Some(Definition {
        name: name.to_owned(),
        simple_name: name[name.rfind('.')? + 1..].to_owned(),
        kind,
        superclass: is_class.then(|| classes.first().copied().unwrap_or(Class::Object)),
        interfaces,
        index: None,
        is_java: false,
        is_record: false,
        members,
        element: None,
        functional,
    })
}

/// The packages whose classes need no import.
const IMPORTED: &[&str] = &[
    "java.io",
    "java.lang",
    "java.net",
    "java.util",
    "groovy.lang",
    "groovy.util",
];

/// The arrays of other classes than `Object` and `String`.
static ARRAYS: Mutex<Vec<Class>> = Mutex::new(Vec::new());

/// The class of arrays of a class, or `None` for `void`.
pub(crate) fn array_of(element: Class) -> Option<Class> {
    let name = match element {
        Class::PrimitiveInt => "[I".into(),
        Class::PrimitiveLong => "[J".into(),
        Class::PrimitiveDouble => "[D".into(),
        Class::PrimitiveByte => "[B".into(),
        Class::PrimitiveChar => "[C".into(),
        Class::PrimitiveShort => "[S".into(),
        Class::PrimitiveFloat => "[F".into(),
        Class::PrimitiveBoolean => "[Z".into(),
        _ if element.is_primitive() => return None,
        _ if element.element().is_some() => format!("[{}", element.name()),
        _ => format!("[L{};", element.name()),
    };
    let mut arrays = ARRAYS.lock().unwrap_or_else(PoisonError::into_inner);
    let known = arrays.iter().find(|array| array.element() == Some(element));
    Some(known.copied().unwrap_or_else(|| {
        let array = Definition {
            name,
            simple_name: format!("{}[]", element.simple_name()),
            kind: ClassKind::Class,
            superclass: Some(match element.is_primitive() {
                true => Class::Object,
                false => Class::ObjectArray,
            }),
            interfaces: Vec::new(),
            index: None,
            is_java: false,
            is_record: false,
            members: Vec::new(),
            element: Some(element),
            functional: OnceLock::new(),
        };
        let array = array.define();
        arrays.push(array);
        array
    }))
}

/// Finds a class of a library by the name a script can use without an import.
pub(crate) fn find(name: &str) -> Option<Class> {
    named(name).or_else(|| {
        LIBRARY.iter().copied().find(|class| {
            let package = class.name().strip_suffix(name);
            let package = package.and_then(|package| package.strip_suffix('.'));
            package.is_some_and(|package| IMPORTED.contains(&package))
        })
    })
}

/// Finds a class of a library by its full name.
pub(crate) fn named(name: &str) -> Option<Class> {
    LIBRARY.iter().copied().find(|class| class.name() == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_classes_know_what_they_extend() {
        let class = |name| Class::find(name).expect(name);
        let throwable = class("Throwable");
        for name in [
            "StackOverflowError",
            "IOException",
            "MissingMethodException",
        ] {
            assert!(class(name).extends(throwable), "{name}");
        }
        assert!(class("ReadOnlyPropertyException").extends(class("MissingPropertyException")));
        assert!(!class("Error").extends(class("Exception")));
        assert!(class("java.lang.Error").extends(Class::Object));
        // This package is not imported.
        assert_eq!(Class::find("TimeoutException"), None);
        assert!(Class::find("java.util.concurrent.TimeoutException").is_some());
    }

    #[test]
    fn a_class_fits_into_two_words() {
        assert!(size_of::<Class>() <= 16);
        assert!(size_of::<crate::Value>() <= 16);
    }
}
