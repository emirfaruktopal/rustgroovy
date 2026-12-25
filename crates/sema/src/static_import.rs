//! Static imports. Like Groovy's compiler, this replaces a name by the member
//! of the class if nothing closer has it.

use rustgroovy_ast::{self as ast, Access, Visibility};
use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_runtime::{Class, capitalized, script_has_property, static_member, static_method};

use crate::{Resolver, Result, overloads};

/// The methods that every object has, with the number of their parameters.
const OF_OBJECTS: &[(&str, usize)] = &[
    ("equals", 1),
    ("getClass", 0),
    ("getMetaClass", 0),
    ("getProperty", 1),
    ("hashCode", 0),
    ("invokeMethod", 2),
    ("notify", 0),
    ("notifyAll", 0),
    ("setMetaClass", 1),
    ("setProperty", 2),
    ("toString", 0),
    ("wait", 0),
    ("wait", 1),
    ("wait", 2),
];

/// Those that every script has besides.
const OF_SCRIPTS: &[(&str, usize)] = &[
    ("evaluate", 1),
    ("getBinding", 0),
    ("print", 1),
    ("printf", 2),
    ("println", 0),
    ("println", 1),
    ("run", 0),
    ("run", 2),
    ("setBinding", 1),
];

impl Resolver<'_> {
    pub(crate) fn check_static_imports(&self) -> Result<()> {
        for import in &self.imports.statics {
            if self.find_class(&import.class).is_none() {
                let feature = format!("the class {}", import.class);
                return Err(Diagnostic::unsupported(feature, import.span));
            }
        }
        Ok(())
    }

    /// `Class.name` for a name that a static import brings in.
    pub(crate) fn imported_property(&self, name: &str, span: Span) -> Option<ast::Expr> {
        if self.imports.statics.is_empty() || self.has_own_property(name) {
            return None;
        }
        let (object, name) = self.imported(name, span, |class, name| {
            self.has_static_property(class, name)
        })?;
        let access = Access::Plain;
        let kind = ast::ExprKind::Property {
            object: Box::new(object),
            name,
            access,
        };
        Some(ast::Expr { kind, span })
    }

    /// The class for a call of a method that a static import brings in, and
    /// the name of the method there.
    pub(crate) fn imported_method(
        &self,
        name: &str,
        args: usize,
        span: Span,
    ) -> Option<(ast::Expr, String)> {
        if self.imports.statics.is_empty() || self.has_own_method(name, args) {
            return None;
        }
        self.imported(name, span, |class, name| {
            self.has_static_method(class, name, args)
        })
    }

    fn imported(
        &self,
        name: &str,
        span: Span,
        has: impl Fn(Class, &str) -> bool,
    ) -> Option<(ast::Expr, String)> {
        let single = self.imports.statics.iter().filter_map(|import| {
            let (member, alias) = import.member.as_ref()?;
            (alias == name).then_some((&import.class, member.as_str()))
        });
        let all = self.imports.statics.iter();
        let all = all.filter(|import| import.member.is_none());
        let mut found = single.chain(all.map(|import| (&import.class, name)));
        let (class, member) = found.find(|(class, member)| {
            self.find_class(class)
                .is_some_and(|class| has(class, member))
        })?;
        let kind = ast::ExprKind::Name(class.clone());
        Some((ast::Expr { kind, span }, member.to_owned()))
    }

    /// Whether the code has a field or property with this name.
    fn has_own_property(&self, name: &str) -> bool {
        let mut at = self.context.class;
        if at.is_none() {
            return script_has_property(name);
        }
        while let Some(index) = at {
            if self.has_member(index, name, false) {
                return true;
            }
            at = self.infos[index].outer;
        }
        false
    }

    /// Whether the code has a method with this name that could take this many
    /// arguments.
    fn has_own_method(&self, name: &str, args: usize) -> bool {
        let mut at = self.context.class;
        let in_script = at.is_none();
        while let Some(index) = at {
            let above = self.with_superclasses(self.classes[index].class);
            let mut methods = above.iter().flat_map(|index| &self.classes[*index].methods);
            if methods.any(|method| {
                let params = &method.function.params;
                let is_rest = params.last().is_some_and(|p| p.class.element().is_some());
                let mut used = method.function.overloads.iter();
                method.function.name == name && used.any(|used| fits(used.len(), is_rest, args))
            }) {
                return true;
            }
            at = self.infos[index].outer;
        }
        if OF_OBJECTS.contains(&(name, args)) {
            return true;
        }
        let earlier = self.names.len() - self.functions.len();
        in_script
            && (OF_SCRIPTS.contains(&(name, args))
                || self.names[..earlier].iter().any(|own| own == name)
                || self.functions.iter().any(|function| {
                    let ty = function.params.last().and_then(|param| param.ty.as_ref());
                    let is_rest = ty.is_some_and(|ty| ty.name.ends_with("[]"));
                    let mut used = overloads(&function.params).into_iter();
                    function.name == name && used.any(|used| fits(used.len(), is_rest, args))
                }))
    }

    /// The numbers of a class of the script and of those that it extends.
    fn with_superclasses(&self, class: Class) -> Vec<usize> {
        let mut found = Vec::new();
        let mut waiting = vec![class];
        while let Some(class) = waiting.pop() {
            if let Some(index) = class.index() {
                found.push(index);
                waiting.extend(class.superclass());
                waiting.extend(class.interfaces());
            }
        }
        found
    }

    fn has_static_method(&self, class: Class, name: &str, args: usize) -> bool {
        if class.is_java() {
            let methods = self.imports.java().map(|java| java.methods(class, name));
            let Some(Ok(methods)) = methods else {
                return false;
            };
            return methods.iter().any(|method| {
                let is_rest = method.params.last().is_some_and(|p| p.element().is_some());
                let fits = fits(method.params.len(), is_rest, args);
                method.is_static && !method.is_hidden && fits
            });
        }
        if class.index().is_none() {
            return static_method(class, name, args);
        }
        if class.is_enum() && matches!((name, args), ("values", 0) | ("valueOf", 1)) {
            return true;
        }
        self.with_superclasses(class).iter().any(|index| {
            self.classes[*index].methods.iter().any(|method| {
                let params = &method.function.params;
                let is_rest = params.last().is_some_and(|p| p.class.element().is_some());
                let mut used = method.function.overloads.iter();
                method.is_static
                    && method.function.name == name
                    && used.any(|used| fits(used.len(), is_rest, args))
            })
        })
    }

    fn has_static_property(&self, class: Class, name: &str) -> bool {
        let getters = ["get", "is"].map(|prefix| format!("{prefix}{}", capitalized(name)));
        if getters
            .iter()
            .any(|getter| self.has_static_method(class, getter, 0))
        {
            return true;
        }
        if class.is_java() {
            let property = self
                .imports
                .java()
                .map(|java| java.property(class, name, true));
            return matches!(property, Some(Ok(property)) if property.reader.is_some());
        }
        if class.index().is_none() {
            return static_member(class, name);
        }
        self.with_superclasses(class).iter().any(|index| {
            self.classes[*index].statics.iter().any(|field| {
                field.name == name && (field.is_property || field.visibility != Visibility::Private)
            })
        })
    }
}

/// Whether a method with this many parameters could take the arguments.
pub(crate) fn fits(params: usize, is_rest: bool, args: usize) -> bool {
    params == args || is_rest && args + 1 >= params
}
