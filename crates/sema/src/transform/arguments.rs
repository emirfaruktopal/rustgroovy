//! The arguments of `@ToString`, `@EqualsAndHashCode` and `@TupleConstructor`.

use rustgroovy_ast::{Annotation, Expr, ExprKind, Literal};
use rustgroovy_diagnostics::{Diagnostic, Span};

use super::unsupported;
use crate::Result;

pub(super) struct Arguments {
    annotation: &'static str,
    pub(super) includes: Option<Vec<String>>,
    excludes: Vec<String>,
    /// The arguments that are `true` or `false`.
    flags: Vec<(&'static str, bool)>,
}

impl Arguments {
    pub(super) fn to_string() -> Self {
        let flags = [
            ("includeNames", false),
            ("includeFields", false),
            ("includeSuper", false),
            ("ignoreNulls", false),
            // Classes of a script have no package.
            ("includePackage", true),
        ];
        Self::defaults("ToString", &flags)
    }

    pub(super) fn equality() -> Self {
        let flags = [
            ("includeFields", false),
            ("callSuper", false),
            ("useCanEqual", true),
            ("useGetters", true),
        ];
        Self::defaults("EqualsAndHashCode", &flags)
    }

    pub(super) fn tuple() -> Self {
        let flags = [
            ("includeProperties", true),
            ("includeFields", false),
            ("includeSuperProperties", false),
            ("callSuper", false),
            ("force", false),
            ("defaults", true),
        ];
        Self::defaults("TupleConstructor", &flags)
    }

    fn defaults(annotation: &'static str, flags: &[(&'static str, bool)]) -> Self {
        Self {
            annotation,
            includes: None,
            excludes: Vec::new(),
            flags: flags.to_vec(),
        }
    }

    /// These defaults with what the annotation says instead.
    pub(super) fn read(mut self, annotation: &Annotation) -> Result<Self> {
        let mut seen = Vec::new();
        for (name, value) in &annotation.args {
            let feature = format!("this value of `{name}`");
            if seen.contains(&name) {
                return unsupported("the same argument twice", value.span);
            }
            seen.push(name);
            if matches!(name.as_str(), "includes" | "excludes") {
                let Some(names) = names_in(value) else {
                    return unsupported(&feature, value.span);
                };
                match name.as_str() {
                    "includes" if names.iter().any(String::is_empty) => {
                        return unsupported(&feature, value.span);
                    }
                    "includes" => self.includes = Some(names),
                    _ => self.excludes = names,
                }
                continue;
            }
            let Some((_, flag)) = self.flags.iter_mut().find(|(flag, _)| flag == name) else {
                return unsupported(&format!("the argument `{name}`"), value.span);
            };
            let ExprKind::Literal(Literal::Boolean(is_set)) = value.kind else {
                return unsupported(&feature, value.span);
            };
            *flag = is_set;
        }
        self.excludes.retain(|name| !name.is_empty());
        if self.includes.is_some() && !self.excludes.is_empty() {
            let problem = "Only one of 'includes' and 'excludes' should be supplied not both.";
            return Err(self.error(problem, annotation.ty.span));
        }
        Ok(self)
    }

    pub(super) fn is_set(&self, name: &str) -> bool {
        self.flags.iter().any(|(flag, set)| *flag == name && *set)
    }

    /// Throws for a name that is not one of `known`.
    pub(super) fn check(&self, known: &[String], span: Span) -> Result<()> {
        let kind = match self.is_set("includeFields") {
            true => "property or field",
            false => "property",
        };
        let includes = self.includes.iter().flatten();
        let includes = includes.filter(|name| self.annotation != "ToString" || *name != "super");
        let excludes = self.excludes.iter().map(|name| ("excludes", name));
        for (argument, name) in excludes.chain(includes.map(|name| ("includes", name))) {
            if !known.contains(name) {
                let problem = format!("'{argument}' {kind} '{name}' does not exist.");
                return Err(self.error(&problem, span));
            }
        }
        Ok(())
    }

    /// Whether `includes` and `excludes` choose a name.
    pub(super) fn chooses(&self, name: &str) -> bool {
        let is = |other: &String| other == name;
        let includes = self.includes.as_ref();
        includes.is_none_or(|names| names.iter().any(is)) && !self.excludes.iter().any(is)
    }

    /// The place of a name in `includes`.
    pub(super) fn place(&self, name: &str) -> Option<usize> {
        self.includes.iter().flatten().position(|n| n == name)
    }

    pub(super) fn error(&self, problem: &str, span: Span) -> Diagnostic {
        let message = format!("Error during @{} processing: {problem}", self.annotation);
        Diagnostic::invalid(message, span)
    }
}

/// The names in `'a, b'` or `['a', 'b']`.
fn names_in(value: &Expr) -> Option<Vec<String>> {
    let text = |expr: &Expr| match &expr.kind {
        ExprKind::Literal(Literal::String(text)) => Some(text.clone()),
        _ => None,
    };
    match &value.kind {
        ExprKind::List(items) => items.iter().map(text).collect(),
        _ => {
            let names = text(value)?;
            Some(names.split(',').map(|name| name.trim().into()).collect())
        }
    }
}
