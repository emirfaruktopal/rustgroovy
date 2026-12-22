//! What the imports of a script bring in.

use std::collections::HashMap;

use rustgroovy_ast as ast;
use rustgroovy_diagnostics::{Diagnostic, Span};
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
];

/// The annotations that an import may bring in.
const ANNOTATIONS: &[&str] = &["groovy.transform.Canonical", "groovy.transform.Immutable"];

#[derive(Debug, Clone, Default)]
pub(crate) struct Imports {
    /// The classes by the name that the script uses for them.
    classes: HashMap<String, Class>,
    packages: Vec<String>,
    /// The names of the imports, for annotations.
    pub(crate) names: Vec<String>,
}

impl Imports {
    /// Adds imports, which may not hide a class of the script.
    pub(crate) fn add(&mut self, imports: &[ast::Import], own: &[(&str, Span)]) -> Result<()> {
        for import in imports {
            self.names.push(import.name.clone());
            if let Some(package) = import.name.strip_suffix(".*") {
                if !PACKAGES.contains(&package) {
                    let feature = format!("imports of the package {package}");
                    return Err(Diagnostic::unsupported(feature, import.span));
                }
                self.packages.push(package.to_owned());
                continue;
            }
            if ANNOTATIONS.contains(&import.name.as_str()) && import.alias.is_none() {
                continue;
            }
            let Some(class) = Class::find(&import.name).filter(|_| import.name.contains('.'))
            else {
                let feature = format!("the class {}", import.name);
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

    /// The class that a name stands for through an import.
    pub(crate) fn find(&self, name: &str) -> Option<Class> {
        if let Some(class) = self.classes.get(name) {
            return Some(*class);
        }
        let mut packages = self.packages.iter();
        packages.find_map(|package| Class::find(&format!("{package}.{name}")))
    }
}
