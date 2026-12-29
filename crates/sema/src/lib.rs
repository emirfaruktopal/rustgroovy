//! Resolves names and types, checks the rules that Groovy's compiler checks,
//! and builds the tree that the interpreter runs.

mod assertion;
mod class;
mod expression;
mod field;
pub mod hir;
mod imports;
mod scope;
mod statement;
mod static_import;
mod traits;
mod transform;

pub use expression::is_closure_method;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use rustgroovy_ast as ast;
use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_jvm::Jvm;
use rustgroovy_runtime::{Class, script_has_method};

use scope::Scope;

type Result<T> = std::result::Result<T, Diagnostic>;

/// Turns the syntax tree into a tree that can run. `class` is the name of the
/// script's class, which is a part of the names of other classes.
pub fn resolve(script: &ast::Script, class: &str) -> Result<hir::Program> {
    resolve_with_java(script, class, None)
}

/// The same for a script that can use the classes of Java libraries.
pub fn resolve_with_java(
    script: &ast::Script,
    class: &str,
    java: Option<Rc<Jvm>>,
) -> Result<hir::Program> {
    let mut resolved = Session {
        class: class.to_owned(),
        imports: imports::Imports::new(java),
        ..Session::default()
    };
    resolved.add(script)?;
    Ok(resolved.program)
}

/// Resolves pieces of code that continue each other. Each one sees the
/// variables, methods and closures of those before, and can replace them.
#[derive(Debug, Clone, Default)]
pub struct Session {
    /// The name of the script's class.
    class: String,
    program: hir::Program,
    infos: Vec<class::Info>,
    /// What is around each closure.
    parents: Vec<Parent>,
    /// The local variables outside of methods.
    scope: Scope,
    /// The traits of the pieces so far, which later classes copy.
    traits: Vec<ast::Class>,
    /// What the imports of the pieces so far bring in.
    imports: imports::Imports,
}

impl Session {
    /// Starts without any code, in a class with this name.
    pub fn new(class: &str, java: Option<Rc<Jvm>>) -> Self {
        let mut session = Self {
            class: class.to_owned(),
            imports: imports::Imports::new(java),
            ..Self::default()
        };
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
            script_class: self.class.clone(),
            classes: program.classes,
            infos: std::mem::take(&mut self.infos),
            context: class::Context::default(),
            type_params: Vec::new(),
            names: names
                .chain(new.map(|function| function.name.clone()))
                .collect(),
            constants: program.constants,
            globals: program.globals,
            fields: Vec::new(),
            static_values: field::Values::default(),
            values: field::Values::default(),
            in_static_field: false,
            closures: program.closures,
            parents: std::mem::take(&mut self.parents),
            current: Parent::Main,
            scope: Scope::default(),
            returns: hir::Returns::Value(Class::Object),
            assertion: None,
            traits: HashSet::new(),
            trait_fields: HashMap::new(),
            imports: Default::default(),
            has_static_code: false,
        };
        let own: Vec<_> = script
            .classes
            .iter()
            .map(|class| (class.name.as_str(), class.name_span))
            .collect();
        self.imports.add(&script.imports, &own)?;
        resolver.imports = self.imports.clone();
        let imports: Vec<_> = self.imports.names.iter().map(String::as_str).collect();
        let is_trait = |name: &str| {
            let mut classes = self.traits.iter().chain(&script.classes);
            classes.any(|class| class.kind == ast::ClassKind::Trait && class.name == name)
        };
        resolver.has_static_code = transform::check_static_code(script, &imports)?;
        let classes = transform::expand_records(&script.classes)?;
        let classes = transform::expand(&classes, &imports, is_trait)?;
        let expanded = traits::expand(&classes, &self.traits)?;
        resolver.traits = expanded.traits;
        resolver.trait_fields = expanded.fields;
        let first_class = resolver.classes.len();
        let classes = resolver.declare_classes(&expanded.classes)?;
        resolver.check_signatures()?;
        resolver.check_static_imports()?;
        resolver.declare_fields(script, program.kept.is_some(), &imports)?;
        let first_closure = resolver.closures.len();
        for (index, class) in classes {
            resolver.class_code(index, class)?;
        }
        let mut functions = Vec::new();
        for (index, function) in script.functions.iter().enumerate() {
            resolver.current = Parent::Function(old.len() + index);
            functions.push(hir::Function {
                is_private: function.is_private,
                ..resolver.function(function)?
            });
        }
        resolver.current = Parent::Main;
        resolver.scope = std::mem::take(&mut self.scope);
        resolver.scope.expect_captured(&script.captured);
        resolver.returns = hir::Returns::Value(Class::Object);
        let statements = resolver.statements(&script.statements)?;
        resolver.name_closures(first_closure, old.len(), first_class);
        self.parents = resolver.parents;
        self.infos = resolver.infos;
        let new_traits = script
            .classes
            .iter()
            .filter(|class| class.kind == ast::ClassKind::Trait);
        self.traits.extend(new_traits.cloned());
        self.program = hir::Program {
            main: hir::Body {
                number: 0,
                slots: resolver.scope.slots(),
                statements,
            },
            initializer: field::initializer(resolver.static_values, resolver.values),
            constants: resolver.constants,
            globals: resolver.globals,
            fields: resolver.fields,
            closures: resolver.closures,
            functions: replaced(old, functions),
            classes: resolver.classes,
            bodies: 0,
            kept: program.kept,
        };
        self.program.number_bodies();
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
    /// The first values of the script's fields.
    Fields,
    Main,
    Function(usize),
    /// The constructors and fields of a class.
    Initializer(usize),
    /// A method of a class, as the numbers of both.
    Method(usize, usize),
    StaticInitializer(usize),
    /// Another closure. Its number is known once it is resolved.
    Closure(usize),
}

struct Resolver<'a> {
    /// The methods that are being resolved.
    functions: &'a [ast::Function],
    /// The names of all methods, also of those before.
    names: Vec<String>,
    /// The name of the script's class.
    script_class: String,
    classes: Vec<hir::ClassCode>,
    infos: Vec<class::Info>,
    /// The class whose code is being resolved.
    context: class::Context,
    /// What the names of type parameters stand for.
    type_params: Vec<(String, Class)>,
    constants: Vec<ast::Literal>,
    globals: Vec<String>,
    /// The variables with `@Field`.
    fields: Vec<hir::ScriptField>,
    /// The code for their first values, that of the static ones first.
    static_values: field::Values,
    values: field::Values,
    /// Whether the first value of a static field is being resolved.
    in_static_field: bool,
    closures: Vec<hir::Closure>,
    /// What is around each closure.
    parents: Vec<Parent>,
    /// The code that is being resolved.
    current: Parent,
    /// The local variables of the method that is being resolved.
    scope: Scope,
    returns: hir::Returns,
    /// The power assertion whose condition is being resolved.
    assertion: Option<assertion::Assertion>,
    /// The names of the traits of the script.
    traits: HashSet<String>,
    /// For the name of each method and field that comes from a trait, the names
    /// of the fields of that trait.
    trait_fields: HashMap<Span, Vec<String>>,
    imports: imports::Imports,
    /// Whether Groovy compiles some of the code statically.
    has_static_code: bool,
}

impl Resolver<'_> {
    /// Finds the class of a declared type.
    fn class(&self, ty: Option<&ast::TypeRef>) -> Result<Class> {
        let Some(ty) = ty else {
            return Ok(Class::Object);
        };
        self.find_class(&ty.name)
            .ok_or_else(|| Diagnostic::unsupported(format!("the type {}", ty.name), ty.span))
    }

    /// Checks that no two methods accept the same arguments. A method with
    /// default values counts as several methods.
    fn check_signatures(&mut self) -> Result<()> {
        let mut seen = HashSet::new();
        for function in self.functions {
            let span = function.name_span;
            if matches!(function.name.as_str(), "run" | "main") {
                return Err(Diagnostic::unsupported("replacing `run` and `main`", span));
            }
            self.type_params = self.type_params(&function.type_params)?;
            let params = function
                .params
                .iter()
                .map(|param| self.class(param.ty.as_ref()))
                .collect::<Result<Vec<_>>>()?;
            self.type_params.clear();
            for used in overloads(&function.params) {
                let classes: Vec<_> = used.into_iter().map(|index| params[index]).collect();
                let name = function.name.as_str();
                let is_supported_hook = matches!(
                    (name, classes.as_slice()),
                    ("methodMissing", [Class::String, Class::Object])
                        | ("propertyMissing", [Class::String])
                );
                if HOOKS.contains(&name) && !is_supported_hook {
                    let feature = format!("a method named {name} with these parameters");
                    return Err(Diagnostic::unsupported(feature, span));
                }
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
        self.scope = self.new_scope(&function.captured);
        let known = self.type_params.len();
        let own = self.type_params(&function.type_params)?;
        self.type_params.extend(own);
        self.returns = self.returned(function.return_type.as_ref())?;
        for ty in &function.throws {
            self.class(Some(ty))?;
        }
        let body = function.body.as_deref().unwrap_or_default();
        let code = self.code(&function.name, &function.params, body);
        self.type_params.truncate(known);
        code
    }

    /// Declares the parameters of a method.
    fn params(&mut self, declared: &[ast::Param]) -> Result<Vec<hir::Param>> {
        let mut params = Vec::new();
        for param in declared {
            let class = self.class(param.ty.as_ref())?;
            let default = match &param.default {
                Some(value) => {
                    let before = self.scope.watch();
                    let value = self.expression(value);
                    let uses = self.scope.watched(before);
                    let value = self.converted(value?, class);
                    let statements = vec![hir::Stmt::Return(Some(value))];
                    let body = hir::Body {
                        number: 0,
                        slots: 0,
                        statements,
                    };
                    Some(hir::Default { body, uses })
                }
                None => None,
            };
            let variable = self.declare(&param.name, class, param.is_final, param.span)?;
            params.push(parameter(variable, class, default));
        }
        Ok(params)
    }

    /// Resolves the parameters and the body of a method or closure.
    fn code(
        &mut self,
        name: &str,
        declared: &[ast::Param],
        body: &[ast::Stmt],
    ) -> Result<hir::Function> {
        let params = self.params(declared)?;
        let mut statements = self.statements(body)?;
        if let hir::Returns::Value(class) = self.returns {
            statement::return_last_value(&mut statements, class);
        }
        Ok(hir::Function {
            class: self.context.class,
            is_private: false,
            name: name.to_owned(),
            params,
            overloads: overloads(declared),
            returns: self.returns,
            body: hir::Body {
                number: 0,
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
                class: self.context.class,
                is_private: false,
                name: "doCall".into(),
                params: Vec::new(),
                overloads: Vec::new(),
                returns: hir::Returns::Value(Class::Object),
                body: hir::Body {
                    number: 0,
                    slots: 0,
                    statements: Vec::new(),
                },
            },
        });

        let mut scope = Scope::new(&closure.captured);
        scope.fields.clone_from(&self.scope.fields);
        let mut captures = Vec::new();
        for name in &closure.names {
            if let Some(local) = self.scope.find_captured(name)
                && let hir::Variable::Shared(slot, class) = local.variable
            {
                scope.add(name, class, local.is_final, true);
                if local.is_object {
                    scope.mark_object();
                }
                captures.push(slot);
            }
        }
        scope.watch();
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
        let uses = self.scope.watched(None);
        self.scope = outer;
        // Its first variables are the captured ones.
        for slot in uses.iter().filter_map(|&slot| captures.get(slot)) {
            self.scope.note(*slot);
        }
        self.returns = returns;
        self.current = current;
        self.closures[index].captures = captures;
        self.closures[index].function = function?;
        Ok(index)
    }

    /// Gives the classes of closures the same names as Groovy, which numbers
    /// them level by level for each class. Only those from `first` on have no
    /// name yet.
    fn name_closures(&mut self, first: usize, first_function: usize, first_class: usize) {
        let script = &self.script_class;
        let mut roots = vec![
            (Parent::Fields, format!("{script}$")),
            (Parent::Main, format!("{script}$_run")),
        ];
        let functions = self.names.iter().enumerate().skip(first_function);
        roots.extend(
            functions.map(|(index, name)| (Parent::Function(index), format!("{script}$_{name}"))),
        );
        self.number_closures(first, first, roots);
        for index in first_class..self.classes.len() {
            let code = &self.classes[index];
            let class = code.class.name();
            let mut roots = vec![(Parent::Initializer(index), format!("{class}$"))];
            roots.extend(code.methods.iter().enumerate().map(|(number, method)| {
                let name = format!("{class}$_{}", method.function.name);
                (Parent::Method(index, number), name)
            }));
            roots.push((
                Parent::StaticInitializer(index),
                format!("{class}$__clinit_"),
            ));
            self.number_closures(first, 0, roots);
        }
    }

    fn number_closures(
        &mut self,
        first: usize,
        mut number: usize,
        mut parents: Vec<(Parent, String)>,
    ) {
        let mut next = 0;
        while let Some((parent, prefix)) = parents.get(next).cloned() {
            next += 1;
            for index in first..self.closures.len() {
                if self.parents[index] == parent {
                    number += 1;
                    let class = format!("{prefix}_closure{number}");
                    parents.push((Parent::Closure(index), format!("{class}$")));
                    self.closures[index].class = class;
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

fn parameter(variable: hir::Variable, class: Class, default: Option<hir::Default>) -> hir::Param {
    let (slot, shared) = match variable {
        hir::Variable::Local(slot, _) => (slot, false),
        hir::Variable::Shared(slot, _) => (slot, true),
        _ => unreachable!("parameters are local"),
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
