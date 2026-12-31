//! What the imports of a script bring in.

use std::collections::HashMap;
use std::rc::Rc;

use rustgroovy_ast as ast;
use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_jvm::Jvm;
use rustgroovy_runtime::Class;

use crate::Result;

/// The packages whose classes cannot hide a class that a script sees without
/// an import. Any other package could, such as `List` in `java.awt`.
const PACKAGES: &[&str] = &[
    "java.lang",
    "java.util",
    "java.io",
    "java.net",
    "groovy.lang",
    "groovy.util",
    "java.math",
    "java.util.regex",
    "java.util.function",
    "groovy.transform",
    "groovy.json",
    "java.time",
    "java.time.format",
    "java.time.temporal",
    "java.text",
];

/// The annotations that an import may bring in.
const ANNOTATIONS: &[&str] = &[
    "groovy.transform.Canonical",
    "groovy.transform.CompileDynamic",
    "groovy.transform.CompileStatic",
    "groovy.transform.EqualsAndHashCode",
    "groovy.transform.Field",
    "groovy.transform.Immutable",
    "groovy.transform.ToString",
    "groovy.transform.TupleConstructor",
    "groovy.transform.TypeChecked",
    "groovy.transform.TypeCheckingMode",
];

#[derive(Debug, Clone, Default)]
pub(crate) struct Imports {
    /// The classes by the name that the script uses for them.
    classes: HashMap<String, Class>,
    packages: Vec<String>,
    /// The names of the imports, for annotations.
    pub(crate) names: Vec<String>,
    pub(crate) statics: Vec<StaticImport>,
    /// Where to look for the classes of Java libraries.
    java: Option<Rc<Jvm>>,
}

/// An import of one static member, or of all that a class has.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StaticImport {
    /// The class as it is written.
    pub(crate) class: String,
    /// The member, and the name that the script uses for it.
    pub(crate) member: Option<(String, String)>,
    pub(crate) span: Span,
}

/// The packages of Java whose classes need no import.
const IMPORTED: &[&str] = &["java.lang", "java.util", "java.io", "java.net"];

impl Imports {
    pub(crate) fn new(java: Option<Rc<Jvm>>) -> Self {
        Self {
            java,
            ..Self::default()
        }
    }

    /// Finds a class that needs no JVM, unless the script gets it from there.
    pub(crate) fn find_built_in(&self, name: &str) -> Option<Class> {
        Class::find(name).filter(|class| self.java.is_none() || !class.is_left_to_java())
    }

    /// Finds a class of a Java library by its full name. Like Groovy, this only
    /// takes names for classes that do not start with a small letter.
    pub(crate) fn find_java(&self, name: &str) -> Option<Class> {
        let simple = name.rsplit('.').next().unwrap_or(name);
        if simple.starts_with(char::is_lowercase) {
            return None;
        }
        self.java.as_ref()?.class(name)
    }

    /// Finds a class of a Java library by the name that a script uses for it,
    /// if no other class has that.
    pub(crate) fn find_in_library(&self, name: &str) -> Option<Class> {
        self.java.as_ref()?;
        let mut packages = IMPORTED.iter();
        let imported = packages.find_map(|package| self.find_java(&format!("{package}.{name}")));
        imported.or_else(|| self.find_java(name))
    }

    /// Adds imports, which may not hide a class of the script.
    pub(crate) fn add(&mut self, imports: &[ast::Import], own: &[(&str, Span)]) -> Result<()> {
        for import in imports {
            if import.is_static {
                self.add_static(import)?;
                continue;
            }
            self.names.push(import.name.clone());
            if let Some(package) = import.name.strip_suffix(".*") {
                if !PACKAGES.contains(&package) && self.java.is_none() {
                    let feature = format!("imports of the package {package}");
                    return Err(Diagnostic::unsupported(feature, import.span));
                }
                self.packages.push(package.to_owned());
                continue;
            }
            if ANNOTATIONS.contains(&import.name.as_str()) && import.alias.is_none() {
                continue;
            }
            let known = self
                .find_built_in(&import.name)
                .filter(|_| import.name.contains('.'));
            let Some(class) = known.or_else(|| self.find_java(&import.name)) else {
                let place = match self.java {
                    Some(_) => ", which is not on the class path",
                    None => "",
                };
                let feature = format!("the class {}{place}", import.name);
                return Err(Diagnostic::unsupported(feature, import.span));
            };
            let simple = import.name.rsplit('.').next().unwrap_or(&import.name);
            let name = import.alias.clone().unwrap_or_else(|| simple.to_owned());
            if let Some(&(_, span)) = own.iter().find(|(own, _)| *own == name) {
                let message = format!("The name {name} is already declared");
                return Err(Diagnostic::invalid(message, span));
            }
            if self
                .classes
                .insert(name.clone(), class)
                .is_some_and(|old| old != class)
            {
                let feature = format!("two imports of the name {name}");
                return Err(Diagnostic::unsupported(feature, import.span));
            }
        }
        Ok(())
    }

    fn add_static(&mut self, import: &ast::Import) -> Result<()> {
        let (class, member) = import.name.rsplit_once('.').unwrap_or_default();
        let name = import.alias.as_deref().unwrap_or(member);
        let new = StaticImport {
            class: class.to_owned(),
            member: (member != "*").then(|| (member.to_owned(), name.to_owned())),
            span: import.span,
        };
        let mut others = self.statics.iter().filter_map(|other| {
            let (member, name) = other.member.as_ref()?;
            Some((&other.class, member, name))
        });
        if others.any(|(c, m, n)| n == name && (c != class || m != member)) {
            let message = format!("The name {name} is already declared");
            return Err(Diagnostic::invalid(message, import.span));
        }
        self.statics.push(new);
        Ok(())
    }

    /// The JVM with the classes of Java libraries.
    pub(crate) fn java(&self) -> Option<&Jvm> {
        self.java.as_deref()
    }

    /// The class that a name stands for through an import.
    pub(crate) fn find(&self, name: &str) -> Option<Class> {
        if let Some(class) = self.classes.get(name) {
            return Some(*class);
        }
        let mut packages = self.packages.iter();
        packages.find_map(|package| {
            let name = format!("{package}.{name}");
            self.find_built_in(&name).or_else(|| self.find_java(&name))
        })
    }
}
