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
    let mut resolved = Session::default();
    resolved.add(script)?;
    Ok(resolved.program)
}

/// Resolves pieces of code that continue each other. Each one sees the
/// variables, methods and closures of those before, and can replace them.
#[derive(Debug, Clone, Default)]
pub struct Session {
    program: hir::Program,
    /// What is around each closure.
    parents: Vec<Parent>,
    /// The local variables outside of methods.
    scope: Scope,
}

impl Session {
    /// Starts without any code.
    pub fn new() -> Self {
        let mut session = Self::default();
        session.program.kept = Some(0);
        session.scope.keep_variables();
        session
    }

    /// Resolves the next piece. `globals` are the names of the variables that
    /// the last one left. The result contains everything so far, but only the
    /// statements of this piece. An error leaves the session as it was.
    pub fn resolve(&mut self, script: &ast::Script, globals: &[String]) -> Result<&hir::Program> {
        let mut next = self.clone();
        next.program.globals = globals.to_vec();
        next.add(script)?;
        let body = &mut next.program.main.statements;
        statement::return_last_value(body, Class::Object);
        next.program.kept = Some(next.scope.len());
        *self = next;
        Ok(&self.program)
    }

    fn add(&mut self, script: &ast::Script) -> Result<()> {
        let program = std::mem::take(&mut self.program);
        let old = program.functions;
        let names = old.iter().map(|function| function.name.clone());
        let new = script.functions.iter();
        let mut resolver = Resolver {
            functions: &script.functions,
            names: names
                .chain(new.map(|function| function.name.clone()))
                .collect(),
            constants: program.constants,
            globals: program.globals,
            closures: program.closures,
            parents: std::mem::take(&mut self.parents),
            current: Parent::Main,
            scope: Scope::default(),
            returns: hir::Returns::Value(Class::Object),
        };
        resolver.check_signatures()?;
        let first_closure = resolver.closures.len();
        let mut functions = Vec::new();
        for (index, function) in script.functions.iter().enumerate() {
            resolver.current = Parent::Function(old.len() + index);
            functions.push(resolver.function(function)?);
        }
        resolver.current = Parent::Main;
        resolver.scope = std::mem::take(&mut self.scope);
        resolver.scope.expect_captured(&script.captured);
        resolver.returns = hir::Returns::Value(Class::Object);
        let statements = resolver.statements(&script.statements)?;
        resolver.name_closures(first_closure, old.len());
        self.parents = resolver.parents;
        self.program = hir::Program {
            main: hir::Body {
                slots: resolver.scope.slots(),
                statements,
            },
            constants: resolver.constants,
            globals: resolver.globals,
            closures: resolver.closures,
            functions: replaced(old, functions),
            kept: program.kept,
        };
        self.scope = resolver.scope;
        Ok(())
    }
}

/// Adds methods. Old ones with the same signature lose their name, because the
/// number of a method must not change.
fn replaced(mut old: Vec<hir::Function>, new: Vec<hir::Function>) -> Vec<hir::Function> {
    let signatures = |function: &hir::Function| -> Vec<Vec<Class>> {
        let classes = |used: &Vec<usize>| used.iter().map(|&i| function.params[i].class).collect();
        function.overloads.iter().map(classes).collect()
    };
    for function in &new {
        let replaces = signatures(function);
        for old in old.iter_mut().filter(|old| old.name == function.name) {
            if signatures(old).iter().any(|old| replaces.contains(old)) {
                old.name.clear();
            }
        }
    }
    old.extend(new);
    old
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

/// The code around a closure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Parent {
    Main,
    Function(usize),
    /// Another closure. Its number is known once it is resolved.
    Closure(usize),
}

struct Resolver<'a> {
    /// The methods that are being resolved.
    functions: &'a [ast::Function],
    /// The names of all methods, also of those before.
    names: Vec<String>,
    constants: Vec<ast::Literal>,
    globals: Vec<String>,
    closures: Vec<hir::Closure>,
    /// What is around each closure.
    parents: Vec<Parent>,
    /// The code that is being resolved.
    current: Parent,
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
        self.scope = Scope::new(&function.captured);
        self.returns = match &function.return_type {
            Some(ty) if ty.name == "void" => hir::Returns::Void,
            ty => hir::Returns::Value(Self::class(ty.as_ref())?),
        };
        self.code(&function.name, &function.params, &function.body)
    }

    /// Resolves the parameters and the body of a method or closure.
    fn code(
        &mut self,
        name: &str,
        declared: &[ast::Param],
        body: &[ast::Stmt],
    ) -> Result<hir::Function> {
        let mut params = Vec::new();
        for param in declared {
            let class = Self::class(param.ty.as_ref())?;
            let default = match &param.default {
                Some(value) => {
                    let value = self.expression(value)?;
                    Some(self.converted(value, class))
                }
                None => None,
            };
            let variable = self.declare(&param.name, class, param.is_final, param.span)?;
            params.push(parameter(variable, class, default));
        }
        let mut statements = self.statements(body)?;
        if let hir::Returns::Value(class) = self.returns {
            statement::return_last_value(&mut statements, class);
        }
        Ok(hir::Function {
            name: name.to_owned(),
            params,
            overloads: overloads(declared),
            returns: self.returns,
            body: hir::Body {
                slots: self.scope.slots(),
                statements,
            },
        })
    }

    /// Resolves a closure and returns its index.
    fn closure(&mut self, closure: &ast::Closure) -> Result<usize> {
        let index = self.closures.len();
        self.parents.push(self.current);
        // Keeps the place until the closures inside of this one have theirs.
        self.closures.push(hir::Closure {
            class: String::new(),
            captures: Vec::new(),
            function: hir::Function {
                name: "doCall".into(),
                params: Vec::new(),
                overloads: Vec::new(),
                returns: hir::Returns::Value(Class::Object),
                body: hir::Body {
                    slots: 0,
                    statements: Vec::new(),
                },
            },
        });

        let mut scope = Scope::new(&closure.captured);
        let mut captures = Vec::new();
        for name in &closure.names {
            if let Some(local) = self.scope.find(name)
                && let hir::Variable::Shared(slot, class) = local.variable
            {
                scope.add(name, class, local.is_final, true);
                captures.push(slot);
            }
        }
        let outer = std::mem::replace(&mut self.scope, scope);
        let returns = std::mem::replace(&mut self.returns, hir::Returns::Value(Class::Object));
        let current = std::mem::replace(&mut self.current, Parent::Closure(index));
        let function = match &closure.params {
            Some(params) => self.code("doCall", params, &closure.body),
            None => {
                let shared = self.scope.is_captured("it");
                let variable = self.scope.add("it", Class::Object, false, shared);
                let it = parameter(variable, Class::Object, None);
                self.code("doCall", &[], &closure.body).map(|mut code| {
                    code.params.push(it);
                    code.overloads = vec![vec![0], Vec::new()];
                    code
                })
            }
        };
        self.scope = outer;
        self.returns = returns;
        self.current = current;
        self.closures[index].captures = captures;
        self.closures[index].function = function?;
        Ok(index)
    }

    /// Gives the classes of closures the same names as Groovy, which numbers
    /// them level by level. Only those from `first` on have no name yet.
    fn name_closures(&mut self, first: usize, first_function: usize) {
        let mut parents = vec![Parent::Main];
        parents.extend((first_function..self.names.len()).map(Parent::Function));
        let mut number = first;
        let mut next = 0;
        while let Some(parent) = parents.get(next).copied() {
            next += 1;
            let prefix = match parent {
                Parent::Main => "$_run".to_owned(),
                Parent::Function(index) => format!("$_{}", self.names[index]),
                Parent::Closure(index) => format!("{}$", self.closures[index].class),
            };
            for index in first..self.closures.len() {
                if self.parents[index] == parent {
                    number += 1;
                    self.closures[index].class = format!("{prefix}_closure{number}");
                    parents.push(Parent::Closure(index));
                }
            }
        }
    }

    fn declare(
        &mut self,
        name: &str,
        class: Class,
        is_final: bool,
        span: Span,
    ) -> Result<hir::Variable> {
        self.scope.declare(name, class, is_final).ok_or_else(|| {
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

fn parameter(variable: hir::Variable, class: Class, default: Option<hir::Expr>) -> hir::Param {
    let (slot, shared) = match variable {
        hir::Variable::Local(slot, _) => (slot, false),
        hir::Variable::Shared(slot, _) => (slot, true),
        hir::Variable::Global(_) => unreachable!("parameters are local"),
    };
    hir::Param {
        slot,
        shared,
        class,
        default,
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
