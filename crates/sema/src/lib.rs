//! Resolves names and types, checks the rules that Groovy's compiler checks,
//! and builds the tree that the interpreter runs.

mod expression;
pub mod hir;
mod scope;
mod statement;

use std::collections::HashSet;

use rustgroovy_ast as ast;
use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_runtime::{Class, script_has_method};

use scope::Scope;

type Result<T> = std::result::Result<T, Diagnostic>;

/// Turns the syntax tree into a tree that can run.
pub fn resolve(script: &ast::Script) -> Result<hir::Program> {
    let mut resolver = Resolver {
        functions: &script.functions,
        constants: Vec::new(),
        globals: Vec::new(),
        scope: Scope::new(),
        returns: hir::Returns::Value(Class::Object),
    };
    resolver.check_signatures()?;
    let mut functions = Vec::new();
    for function in &script.functions {
        functions.push(resolver.function(function)?);
    }
    resolver.scope = Scope::new();
    resolver.returns = hir::Returns::Value(Class::Object);
    let statements = resolver.statements(&script.statements)?;
    Ok(hir::Program {
        main: hir::Body {
            slots: resolver.scope.slots(),
            statements,
        },
        constants: resolver.constants,
        globals: resolver.globals,
        functions,
    })
}

/// Methods that Groovy calls on its own.
const HOOKS: &[&str] = &[
    "get",
    "getProperty",
    "invokeMethod",
    "methodMissing",
    "propertyMissing",
    "set",
    "setProperty",
];

struct Resolver<'a> {
    functions: &'a [ast::Function],
    constants: Vec<ast::Literal>,
    globals: Vec<String>,
    /// The local variables of the method that is being resolved.
    scope: Scope,
    returns: hir::Returns,
}

impl Resolver<'_> {
    /// Finds the class of a declared type.
    fn class(ty: Option<&ast::TypeRef>) -> Result<Class> {
        let Some(ty) = ty else {
            return Ok(Class::Object);
        };
        Class::find(&ty.name)
            .ok_or_else(|| Diagnostic::unsupported(format!("the type {}", ty.name), ty.span))
    }

    /// Checks that no two methods accept the same arguments. A method with
    /// default values counts as several methods.
    fn check_signatures(&self) -> Result<()> {
        let mut seen = HashSet::new();
        for function in self.functions {
            let span = function.name_span;
            if matches!(function.name.as_str(), "run" | "main") {
                return Err(Diagnostic::unsupported("replacing `run` and `main`", span));
            }
            if HOOKS.contains(&function.name.as_str()) {
                let feature = format!("a method named {}", function.name);
                return Err(Diagnostic::unsupported(feature, span));
            }
            let params = function
                .params
                .iter()
                .map(|param| Self::class(param.ty.as_ref()))
                .collect::<Result<Vec<_>>>()?;
            for used in overloads(&function.params) {
                let classes: Vec<_> = used.into_iter().map(|index| params[index]).collect();
                if is_built_in(&function.name, &classes) {
                    return Err(Diagnostic::unsupported(
                        "replacing a method that every script has",
                        span,
                    ));
                }
                if !seen.insert((function.name.as_str(), classes)) {
                    let message = "a method with this name and these parameters already exists";
                    return Err(Diagnostic::invalid(message, span));
                }
            }
        }
        Ok(())
    }

    fn function(&mut self, function: &ast::Function) -> Result<hir::Function> {
        self.scope = Scope::new();
        self.returns = match &function.return_type {
            Some(ty) if ty.name == "void" => hir::Returns::Void,
            ty => hir::Returns::Value(Self::class(ty.as_ref())?),
        };
        let mut params = Vec::new();
        for param in &function.params {
            let class = Self::class(param.ty.as_ref())?;
            let default = match &param.default {
                Some(value) => {
                    let value = self.expression(value)?;
                    Some(self.converted(value, class))
                }
                None => None,
            };
            self.declare(&param.name, class, param.is_final, param.span)?;
            params.push(hir::Param { class, default });
        }
        let mut statements = self.statements(&function.body)?;
        if let hir::Returns::Value(class) = self.returns {
            statement::return_last_value(&mut statements, class);
        }
        Ok(hir::Function {
            name: function.name.clone(),
            params,
            overloads: overloads(&function.params),
            returns: self.returns,
            body: hir::Body {
                slots: self.scope.slots(),
                statements,
            },
        })
    }

    fn declare(
        &mut self,
        name: &str,
        class: Class,
        is_final: bool,
        span: Span,
    ) -> Result<hir::Variable> {
        self.scope
            .declare(name, class, is_final)
            .map(|slot| hir::Variable::Local(slot, class))
            .ok_or_else(|| {
                let message = format!("the variable {name} already exists here");
                Diagnostic::invalid(message, span)
            })
    }

    fn global(&mut self, name: &str) -> usize {
        if let Some(index) = self.globals.iter().position(|global| global == name) {
            return index;
        }
        self.globals.push(name.to_owned());
        self.globals.len() - 1
    }
}

/// The parameters that receive the arguments, for each number of arguments that
/// a method accepts. The last parameters with a default value go without an
/// argument first.
fn overloads(params: &[ast::Param]) -> Vec<Vec<usize>> {
    let mut used: Vec<usize> = (0..params.len()).collect();
    let mut overloads = vec![used.clone()];
    while let Some(last) = used.iter().rposition(|&i| params[i].default.is_some()) {
        used.remove(last);
        overloads.push(used.clone());
    }
    overloads
}

/// Whether every script already has a method with exactly these parameters that
/// a script is likely to replace.
fn is_built_in(name: &str, params: &[Class]) -> bool {
    script_has_method(name)
        && match name {
            "println" | "print" => params.is_empty() || params == [Class::Object],
            "printf" => params == [Class::String, Class::Object],
            "equals" => true,
            _ => params.is_empty(),
        }
}
