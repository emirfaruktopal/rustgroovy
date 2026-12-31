//! Classes, interfaces and enums of a script.

use rustgroovy_ast::{self as ast, ClassKind, Member, Modifiers, Visibility};
use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_runtime::{self as runtime, Class, Definition, capitalized, has_property};

use crate::expression::unrecorded;
use crate::hir::{self, Action, Expr, ExprKind, Field, Stmt, Variable};
use crate::scope::Scope;
use crate::static_import::could_take;
use crate::{Parent, Resolver, Result, overloads};

/// What is known about a class besides its code.
#[derive(Debug, Clone)]
pub(crate) struct Info {
    /// The simple name, which is empty for an anonymous class.
    name: String,
    full_name: String,
    kind: ClassKind,
    pub(crate) outer: Option<usize>,
    /// Whether its objects belong to no object of the class around it.
    is_static: bool,
    is_final: bool,
    is_abstract: bool,
    /// Whether it was declared as a trait.
    is_trait: bool,
    is_record: bool,
    /// Whether its class exists, or is being created.
    state: State,
    type_params: Vec<(String, Class)>,
    /// The abstract methods that it does not implement.
    missing: Vec<Demand>,
    /// The local variables of the code around an anonymous class, with their
    /// types and whether they are final.
    captured: Vec<(String, Class, bool)>,
}

/// Whether a field is final, its declaration and its first value.
type FirstValue<'d> = (bool, &'d ast::Variable, &'d ast::Expr);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    New,
    Busy,
    Defined,
}

/// A method that a class has to implement.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Demand {
    name: String,
    params: Vec<Class>,
    /// Whether a class can use other types for the parameters, because they
    /// come from type parameters.
    is_generic: bool,
}

/// The class whose code is being resolved, and what it can use.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Context {
    pub(crate) class: Option<usize>,
    /// Whether there is no object.
    pub(crate) is_static: bool,
    /// Whether final fields can be assigned.
    pub(crate) initializes: bool,
    /// The name of the method if it comes from a trait.
    pub(crate) trait_method: Option<Span>,
}

/// What a name for a class stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Found {
    Own(usize),
    Library(Class),
}

/// The state of the resolver around a class or method.
struct Saved {
    scope: Scope,
    returns: hir::Returns,
    current: Parent,
    context: Context,
    type_params: Vec<(String, Class)>,
}

fn invalid<T>(message: impl Into<String>, span: Span) -> Result<T> {
    Err(Diagnostic::invalid(message.into(), span))
}

fn unsupported<T>(feature: impl Into<String>, span: Span) -> Result<T> {
    Err(Diagnostic::unsupported(feature.into(), span))
}

impl Resolver<'_> {
    /// Resolves the classes that a script declares, but not their code.
    pub(crate) fn declare_classes<'a>(
        &mut self,
        classes: &'a [ast::Class],
    ) -> Result<Vec<(usize, &'a ast::Class)>> {
        let first = self.classes.len();
        let mut declared = Vec::new();
        for class in classes {
            self.collect(class, None, &mut declared)?;
        }
        let mut order = Vec::new();
        for index in first..self.classes.len() {
            self.define(index, first, &declared, &mut order)?;
        }
        for index in first..self.classes.len() {
            self.add_type_params(index, declared[index - first])?;
        }
        for index in order {
            self.members(index, declared[index - first])?;
        }
        let numbers = first..self.classes.len();
        Ok(numbers.zip(declared).collect())
    }

    /// Gives a class and the classes in it their numbers.
    fn collect<'a>(
        &mut self,
        class: &'a ast::Class,
        outer: Option<usize>,
        declared: &mut Vec<&'a ast::Class>,
    ) -> Result<()> {
        let first = self.classes.len() - declared.len();
        let exists = self.infos[first..]
            .iter()
            .any(|info| info.outer == outer && info.name == class.name);
        let modifiers = class.modifiers;
        if exists {
            let message = format!("the class {} already exists here", class.name);
            return invalid(message, class.name_span);
        }
        if modifiers.is_default || modifiers.overrides || (modifiers.is_static && outer.is_none()) {
            return invalid("this modifier is not allowed for a class", class.name_span);
        }
        if modifiers.is_abstract && (modifiers.is_final || class.kind == ClassKind::Enum) {
            return invalid("this class cannot be abstract", class.name_span);
        }
        let in_interface =
            outer.is_some_and(|outer| self.infos[outer].kind == ClassKind::Interface);
        let is_static = modifiers.is_static
            || outer.is_none()
            || in_interface
            || class.kind != ClassKind::Class;
        let index = self.add_class(class, outer, is_static);
        declared.push(class);
        for member in &class.members {
            if let Member::Class(inner) = member {
                self.collect(inner, Some(index), declared)?;
            }
        }
        Ok(())
    }

    fn add_class(&mut self, class: &ast::Class, outer: Option<usize>, is_static: bool) -> usize {
        let is_anonymous = class.name.starts_with(|c: char| c.is_ascii_digit());
        let full_name = match outer {
            Some(outer) => format!("{}${}", self.infos[outer].full_name, class.name),
            None if is_anonymous => format!("{}${}", self.script_class, class.name),
            None => class.name.clone(),
        };
        self.infos.push(Info {
            name: if is_anonymous {
                String::new()
            } else {
                class.name.clone()
            },
            full_name,
            kind: class.kind,
            outer,
            is_static,
            is_final: class.modifiers.is_final,
            is_abstract: class.modifiers.is_abstract,
            is_trait: outer.is_none() && self.traits.contains(&class.name),
            is_record: class.record.is_some(),
            state: State::New,
            type_params: Vec::new(),
            missing: Vec::new(),
            captured: Vec::new(),
        });
        self.classes.push(hir::ClassCode {
            class: Class::Object,
            outer,
            is_anonymous,
            captures: Vec::new(),
            fields: Vec::new(),
            statics: Vec::new(),
            methods: Vec::new(),
            constructors: Vec::new(),
            initializer: hir::Body::default(),
            static_initializer: hir::Body::default(),
            constants: 0,
        });
        self.classes.len() - 1
    }

    /// Creates a class after those that it extends.
    fn define(
        &mut self,
        index: usize,
        first: usize,
        declared: &[&ast::Class],
        order: &mut Vec<usize>,
    ) -> Result<()> {
        let decl = declared[index - first];
        match self.infos[index].state {
            State::Defined => return Ok(()),
            State::Busy => return invalid("this class extends itself", decl.name_span),
            State::New => self.infos[index].state = State::Busy,
        }
        let mut above = Vec::new();
        for ty in decl.superclass.iter().chain(&decl.interfaces) {
            let context = Context {
                class: self.infos[index].outer,
                ..Context::default()
            };
            let outer = std::mem::replace(&mut self.context, context);
            let found = self.lookup(&ty.name);
            self.context = outer;
            above.push(match found {
                Some(Found::Own(other)) => {
                    if other >= first {
                        self.define(other, first, declared, order)?;
                    }
                    self.classes[other].class
                }
                Some(Found::Library(class)) => class,
                None => return unsupported(format!("the type {}", ty.name), ty.span),
            });
        }
        let superclass = decl
            .superclass
            .as_ref()
            .map(|ty| (above.remove(0), ty.span));
        let interfaces = above.into_iter().zip(&decl.interfaces);
        let interfaces: Vec<_> = interfaces.map(|(class, ty)| (class, ty.span)).collect();
        self.create(index, superclass, &interfaces)?;
        order.push(index);
        Ok(())
    }

    /// Creates the class of a declaration whose types are known.
    fn create(
        &mut self,
        index: usize,
        superclass: Option<(Class, Span)>,
        interfaces: &[(Class, Span)],
    ) -> Result<()> {
        let info = &self.infos[index];
        if let Some((class, span)) = superclass {
            if class.is_interface() {
                return invalid("use `implements` for an interface", span);
            }
            let own = class.index().map(|index| &self.infos[index]);
            let is_constant = self.classes[index].is_anonymous && class.is_enum();
            if own.is_some_and(|own| own.is_final || own.kind == ClassKind::Enum) && !is_constant {
                let message = format!("the class {} cannot be extended", class.name());
                return invalid(message, span);
            }
            let library = class == Class::Object || class.is_throwable() && !class.is_java();
            if own.is_none() && !library {
                return unsupported(format!("extending {}", class.name()), span);
            }
            if let Some(own) = own
                && !own.is_static
                && !self.classes[index].is_anonymous
                && own.outer != info.outer
            {
                return unsupported("extending an inner class from elsewhere", span);
            }
        }
        for (class, span) in interfaces {
            if !class.is_interface() {
                return invalid("only interfaces can be implemented", *span);
            }
            let known = matches!(
                class,
                Class::Comparable | Class::Iterable | Class::Defined(_)
            );
            if !known || class.is_java() || class.name() == "java.lang.Cloneable" {
                return unsupported(format!("implementing {}", class.name()), *span);
            }
        }
        let kind = match info.kind {
            ClassKind::Interface => runtime::ClassKind::Interface,
            ClassKind::Enum => runtime::ClassKind::Enum,
            ClassKind::Class if info.is_abstract => runtime::ClassKind::Abstract,
            ClassKind::Class => runtime::ClassKind::Class,
            ClassKind::Trait => unreachable!("traits become interfaces first"),
        };
        let above = match info.kind {
            ClassKind::Interface => None,
            ClassKind::Enum => Class::named("java.lang.Enum"),
            _ => Some(superclass.map_or(Class::Object, |(class, _)| class)),
        };
        let is_constant = self.classes[index].is_anonymous
            && superclass.is_some_and(|(class, _)| class.is_enum());
        let interfaces = interfaces.iter().map(|(class, _)| *class).collect();
        let definition = Definition {
            name: info.full_name.clone(),
            // The class of a constant with a body has no name in code, but Java
            // does not take it for an anonymous class.
            simple_name: match info.full_name.rsplit_once('$') {
                Some((_, number)) if is_constant => number.to_owned(),
                _ => info.name.clone(),
            },
            kind,
            superclass: above,
            interfaces,
            index: Some(index),
            is_java: false,
            is_record: info.is_record,
            members: Vec::new(),
            element: None,
            functional: Default::default(),
        };
        self.classes[index].class = definition.define();
        self.infos[index].state = State::Defined;
        Ok(())
    }

    fn add_type_params(&mut self, index: usize, decl: &ast::Class) -> Result<()> {
        let saved = self.enter(index, false, Parent::Main);
        let params = self.type_params(&decl.type_params);
        self.leave(saved);
        self.infos[index].type_params = params?;
        Ok(())
    }

    /// The classes that type parameters stand for at run time.
    pub(crate) fn type_params(
        &mut self,
        params: &[ast::TypeParam],
    ) -> Result<Vec<(String, Class)>> {
        let mut resolved = Vec::new();
        for param in params {
            let class = match &param.bound {
                Some(bound) => {
                    let earlier = resolved
                        .iter()
                        .find(|(name, _): &&(String, Class)| *name == bound.name);
                    match earlier {
                        Some((_, class)) => *class,
                        None => self.class(Some(bound))?,
                    }
                }
                None => Class::Object,
            };
            resolved.push((param.name.clone(), class));
        }
        Ok(resolved)
    }

    /// Starts with the code of a class.
    fn enter(&mut self, index: usize, is_static: bool, current: Parent) -> Saved {
        let mut type_params = Vec::new();
        let mut at = Some(index);
        while let Some(index) = at {
            let info = &self.infos[index];
            type_params.splice(0..0, info.type_params.iter().cloned());
            at = info.outer;
        }
        let context = Context {
            class: Some(index),
            is_static,
            initializes: false,
            trait_method: None,
        };
        Saved {
            scope: std::mem::take(&mut self.scope),
            returns: std::mem::replace(&mut self.returns, hir::Returns::Void),
            current: std::mem::replace(&mut self.current, current),
            context: std::mem::replace(&mut self.context, context),
            type_params: std::mem::replace(&mut self.type_params, type_params),
        }
    }

    fn leave(&mut self, saved: Saved) {
        self.scope = saved.scope;
        self.returns = saved.returns;
        self.current = saved.current;
        self.context = saved.context;
        self.type_params = saved.type_params;
    }

    /// The scope for code of a class. The variables that an anonymous class
    /// shares with the code around it come first.
    pub(crate) fn new_scope(&self, captured: &std::collections::BTreeSet<String>) -> Scope {
        let mut scope = Scope::new(captured);
        if let Some(index) = self.context.class {
            for (name, class, is_final) in &self.infos[index].captured {
                scope.add(name, *class, *is_final, true);
            }
            scope.hide_all();
        }
        scope
    }

    /// Resolves the fields and methods of a class, but not their code.
    fn members(&mut self, index: usize, decl: &ast::Class) -> Result<()> {
        let saved = self.enter(index, false, Parent::Main);
        let result = self.add_members(index, decl);
        self.leave(saved);
        result
    }

    fn add_members(&mut self, index: usize, decl: &ast::Class) -> Result<()> {
        let class = self.classes[index].class;
        let mut fields = match class.superclass() {
            Some(above) if let Some(above) = above.index() => self.classes[above].fields.clone(),
            Some(above) if above.is_throwable() => {
                let cause = Class::find("java.lang.Throwable").unwrap_or(Class::Object);
                vec![
                    library_field("detailMessage", Class::String),
                    library_field("cause", cause),
                ]
            }
            _ if class.is_enum() => vec![
                library_field("name", Class::String),
                library_field("ordinal", Class::PrimitiveInt),
            ],
            _ => Vec::new(),
        };
        let is_interface = decl.kind == ClassKind::Interface;
        let is_constant = self.classes[index].is_anonymous && class.is_enum();
        if !self.infos[index].is_static && !is_constant {
            fields.push(Field {
                owner: Some(index),
                ..library_field(hir::OUTER_FIELD, Class::Object)
            });
        }
        let mut statics: Vec<Field> = Vec::new();
        for constant in &decl.constants {
            if statics.iter().any(|field| field.name == constant.name) {
                return invalid("this constant already exists", constant.span);
            }
            statics.push(Field {
                name: constant.name.clone(),
                class,
                owner: Some(index),
                visibility: Visibility::Public,
                is_final: true,
                is_property: false,
                is_from_trait: false,
            });
        }
        self.classes[index].constants = statics.len();

        let mut methods = Vec::new();
        let mut properties = Vec::new();
        for member in &decl.members {
            match member {
                Member::Field {
                    modifiers,
                    ty,
                    variable,
                } => {
                    if modifiers.is_abstract || modifiers.is_default || modifiers.overrides {
                        return invalid("this modifier is not allowed for a field", variable.span);
                    }
                    let mut own = statics.iter().chain(&fields);
                    if own.any(|f| f.owner == Some(index) && f.name == variable.name) {
                        let message = format!("the field {} already exists", variable.name);
                        return invalid(message, variable.span);
                    }
                    let is_static = modifiers.is_static || is_interface;
                    let field = Field {
                        name: variable.name.clone(),
                        class: self.class(ty.as_ref())?,
                        owner: Some(index),
                        visibility: match modifiers.visibility {
                            Some(visibility) => visibility,
                            None if is_interface => Visibility::Public,
                            None => Visibility::Private,
                        },
                        is_final: modifiers.is_final || is_interface,
                        is_property: modifiers.visibility.is_none() && !is_interface,
                        is_from_trait: self.trait_fields.contains_key(&variable.span),
                    };
                    let list = if is_static { &mut statics } else { &mut fields };
                    if field.is_property {
                        properties.push((list.len(), is_static, field.clone()));
                    }
                    list.push(field);
                }
                Member::Method(modifiers, function) => {
                    let method = self.method(decl.kind, index, *modifiers, function)?;
                    add_method(&mut methods, method, function.name_span)?;
                }
                Member::Constructor(modifiers, function) => {
                    self.check_constructor(decl, *modifiers, function)?;
                    let code = self.signature(function)?;
                    let constructors = &self.classes[index].constructors;
                    let same = constructors
                        .iter()
                        .any(|other| share_signature(&other.function, &code));
                    if same {
                        let message = "a constructor with these parameters already exists";
                        return invalid(message, function.name_span);
                    }
                    let constructor = hir::Constructor { function: code };
                    self.classes[index].constructors.push(constructor);
                }
                Member::Initializer { .. } if is_interface => {
                    return invalid("an interface has no initializers", decl.name_span);
                }
                Member::Initializer { .. } => {}
                Member::Class(_) if self.classes[index].is_anonymous => {
                    return unsupported("a class in an anonymous class", decl.name_span);
                }
                Member::Class(_) => {}
            }
        }
        for (slot, is_static, field) in properties {
            add_accessors(index, &mut methods, slot, is_static, &field);
        }
        self.classes[index].fields = fields;
        self.classes[index].statics = statics;
        self.classes[index].methods = methods;
        self.check_methods(index, decl)
    }

    fn check_constructor(
        &self,
        decl: &ast::Class,
        modifiers: Modifiers,
        function: &ast::Function,
    ) -> Result<()> {
        let is_enum = decl.kind == ClassKind::Enum;
        if decl.kind == ClassKind::Interface
            || modifiers.is_static
            || modifiers.is_final
            || modifiers.is_abstract
            || modifiers.is_default
            || (is_enum && !matches!(modifiers.visibility, None | Some(Visibility::Private)))
        {
            return invalid("this constructor is not allowed here", function.name_span);
        }
        Ok(())
    }

    /// Resolves the parameters of a method, but not its code.
    fn signature(&mut self, function: &ast::Function) -> Result<hir::Function> {
        let known = self.type_params.len();
        let own = self.type_params(&function.type_params)?;
        self.type_params.extend(own);
        let mut params = Vec::new();
        for (slot, param) in function.params.iter().enumerate() {
            params.push(hir::Param {
                slot,
                shared: false,
                class: self.class(param.ty.as_ref())?,
                default: None,
            });
        }
        let returns = self.returned(function.return_type.as_ref())?;
        self.type_params.truncate(known);
        Ok(hir::Function {
            class: self.context.class,
            is_private: false,
            name: function.name.clone(),
            params,
            overloads: overloads(&function.params),
            returns,
            body: hir::Body::default(),
        })
    }

    pub(crate) fn returned(&self, ty: Option<&ast::TypeRef>) -> Result<hir::Returns> {
        Ok(match ty {
            Some(ty) if ty.name == "void" => hir::Returns::Void,
            ty => hir::Returns::Value(self.class(ty)?),
        })
    }

    fn method(
        &mut self,
        kind: ClassKind,
        index: usize,
        modifiers: Modifiers,
        function: &ast::Function,
    ) -> Result<hir::Method> {
        let span = function.name_span;
        let is_interface = kind == ClassKind::Interface;
        let has_body = function.body.is_some();
        let is_abstract = modifiers.is_abstract || (is_interface && !has_body);
        if is_abstract == has_body {
            return invalid("only abstract methods have no body", span);
        }
        if is_abstract
            && (modifiers.is_static
                || modifiers.is_final
                || modifiers.is_default
                || modifiers.visibility == Some(Visibility::Private))
        {
            return invalid("an abstract method cannot have this modifier", span);
        }
        if is_abstract && kind == ClassKind::Class && !self.infos[index].is_abstract {
            return invalid("only abstract classes can have abstract methods", span);
        }
        if is_interface {
            if modifiers
                .visibility
                .is_some_and(|v| v != Visibility::Public)
                || modifiers.is_final
            {
                return unsupported("this modifier in an interface", span);
            }
            if has_body && !modifiers.is_default && !modifiers.is_static {
                return invalid("this method needs the modifier `default`", span);
            }
        } else if modifiers.is_default {
            return invalid("`default` is only allowed in an interface", span);
        }
        let code = self.signature(function)?;
        for used in &code.overloads {
            let params: Vec<_> = used.iter().map(|&param| code.params[param].class).collect();
            if is_hook(&function.name, &params, modifiers.is_static) {
                let feature = format!("a method named {} with these parameters", function.name);
                return unsupported(feature, span);
            }
        }
        Ok(hir::Method {
            function: code,
            visibility: modifiers.visibility.unwrap_or(Visibility::Public),
            is_static: modifiers.is_static,
            is_final: modifiers.is_final,
            is_from_trait: self.trait_fields.contains_key(&function.name_span),
            action: if is_abstract {
                Action::Abstract
            } else {
                Action::Run
            },
        })
    }

    /// Checks the methods of a class against those that it inherits.
    fn check_methods(&mut self, index: usize, decl: &ast::Class) -> Result<()> {
        let class = self.classes[index].class;
        let mut above = Vec::new();
        superclasses(class, &mut above);
        let own = &self.classes[index].methods;
        let declared = decl.members.iter().filter_map(|member| match member {
            Member::Method(modifiers, function) => Some((modifiers, function)),
            _ => None,
        });
        for ((modifiers, function), method) in declared.zip(own) {
            let span = function.name_span;
            let name = &function.name;
            let mixed = own.iter().any(|other| {
                other.action == Action::Run
                    && other.function.name == *name
                    && (other.visibility == Visibility::Private)
                        != (method.visibility == Visibility::Private)
            });
            if mixed {
                let message = "private and public methods cannot have the same name";
                return invalid(message, span);
            }
            let mut replaces = false;
            for other in &above {
                for used in &method.function.overloads {
                    let params: Vec<_> = used
                        .iter()
                        .map(|&p| method.function.params[p].class)
                        .collect();
                    let returned = library_method(*other, name, &params);
                    if let Some(returns) = returned {
                        replaces = true;
                        check_returns(method.function.returns, returns, name, span)?;
                        if is_final_in_library(*other, name) {
                            return invalid(format!("{name}() cannot be replaced"), span);
                        }
                        if method.visibility != Visibility::Public || method.is_static {
                            return invalid(format!("{name}() has to be public"), span);
                        }
                    }
                }
                let Some(other) = other.index() else {
                    continue;
                };
                let other_kind = self.infos[other].kind;
                for inherited in &self.classes[other].methods {
                    if inherited.visibility == Visibility::Private
                        || inherited.function.name != *name
                        || !share_signature(&inherited.function, &method.function)
                        || (inherited.is_static && other_kind == ClassKind::Interface)
                    {
                        continue;
                    }
                    replaces = true;
                    // A static method hides the inherited one, whatever that is.
                    if method.is_static && other_kind != ClassKind::Trait {
                        if method.visibility == Visibility::Private {
                            let feature = "a private static method that hides an inherited one";
                            return unsupported(feature, span);
                        }
                        continue;
                    }
                    check_returns(
                        method.function.returns,
                        inherited.function.returns,
                        name,
                        span,
                    )?;
                    let weaker = match method.visibility {
                        Visibility::Public => false,
                        Visibility::Protected => inherited.visibility == Visibility::Public,
                        Visibility::Private => true,
                    };
                    if inherited.is_static && !method.is_static {
                        let feature = "a method that replaces an inherited static one";
                        return unsupported(feature, span);
                    }
                    if inherited.is_final || weaker || method.is_static {
                        let message = format!("{name}() cannot replace the inherited method");
                        return invalid(message, span);
                    }
                }
            }
            if modifiers.overrides && !replaces {
                return unsupported("`@Override` on this method", span);
            }
        }
        self.check_demands(index, decl, &above)?;
        self.check_super_constructor(index, decl)
    }

    /// Checks that a class implements all abstract methods.
    fn check_demands(&mut self, index: usize, decl: &ast::Class, above: &[Class]) -> Result<()> {
        let class = self.classes[index].class;
        let mut demands: Vec<Demand> = Vec::new();
        let direct = class.superclass().into_iter();
        for other in direct.chain(class.interfaces().iter().copied()) {
            match other.index() {
                Some(other) => demands.extend(self.infos[other].missing.iter().cloned()),
                None => library_demands(other, &mut demands),
            }
        }
        for member in &decl.members {
            let Member::Method(modifiers, function) = member else {
                continue;
            };
            if modifiers.is_abstract || function.body.is_none() {
                let classes = self.signature(function)?.params;
                let known = self.type_params.iter();
                let own = function.type_params.iter().map(|param| &param.name);
                let generic: Vec<_> = known.map(|(name, _)| name).chain(own).collect();
                let params = function.params.iter();
                demands.push(Demand {
                    name: function.name.clone(),
                    params: classes.iter().map(|param| param.class).collect(),
                    is_generic: params
                        .filter_map(|param| param.ty.as_ref())
                        .any(|ty| generic.contains(&&ty.name)),
                });
            }
        }
        demands.retain(|demand| {
            let chain = std::iter::once(class).chain(above.iter().copied());
            let mut own = chain
                .clone()
                .filter_map(Class::index)
                .flat_map(|index| &self.classes[index].methods);
            let is_library = chain
                .filter(|class| !class.is_interface())
                .any(|class| library_method(class, &demand.name, &demand.params).is_some());
            !is_library && !own.any(|method| implements(method, demand))
        });
        let has_bodies = !decl.constants.is_empty()
            && decl
                .constants
                .iter()
                .all(|constant| constant.body.is_some());
        let may_miss = match self.infos[index].kind {
            ClassKind::Interface => true,
            ClassKind::Enum => has_bodies,
            ClassKind::Class => self.infos[index].is_abstract,
            ClassKind::Trait => unreachable!("traits become interfaces first"),
        };
        if let Some(demand) = demands.first()
            && !may_miss
        {
            let message = format!("this class has to implement {}()", demand.name);
            return invalid(message, decl.name_span);
        }
        self.infos[index].missing = demands;
        if let Some(demand) = self.single_method(class)
            && let Some(definition) = class.definition()
        {
            let _ = definition.functional.set(demand.params.len());
        }
        Ok(())
    }

    /// The only abstract method of a class or interface.
    fn single_method(&self, class: Class) -> Option<Demand> {
        let mut demands = Vec::new();
        match class.index() {
            Some(index) => demands.extend(self.infos[index].missing.iter().cloned()),
            None => library_demands(class, &mut demands),
        }
        demands
            .retain(|demand| library_method(Class::Object, &demand.name, &demand.params).is_none());
        let first = demands.pop()?;
        let same = |other: &Demand| other.name == first.name && other.params == first.params;
        demands.iter().all(same).then_some(first)
    }

    /// Calling an expression whose type only has one abstract method calls
    /// that method. Returns its name and parameters.
    pub(crate) fn functional_call(&self, callee: &Expr) -> Option<(String, Vec<Class>)> {
        let class = match unrecorded(callee).kind {
            ExprKind::Read(
                Variable::Local(_, class)
                | Variable::Shared(_, class)
                | Variable::Field(_, class)
                | Variable::Static(_, _, class),
            )
            | ExprKind::Cast(class, _)
            | ExprKind::As(class, _) => class,
            _ => return None,
        };
        let demand = self.single_method(class)?;
        Some((demand.name, demand.params))
    }

    /// Checks that constructors which do not call another one can be compiled.
    fn check_super_constructor(&self, index: usize, decl: &ast::Class) -> Result<()> {
        if self.classes[index].is_anonymous || decl.kind != ClassKind::Class {
            return Ok(());
        }
        let Some(above) = self.classes[index].class.superclass() else {
            return Ok(());
        };
        let accepts_nothing = match above.index() {
            Some(above) => {
                let constructors = &self.classes[above].constructors;
                constructors.is_empty()
                    || constructors
                        .iter()
                        .any(|c| c.function.overloads.iter().any(Vec::is_empty))
            }
            None => above.definition().is_none_or(|definition| {
                let mut members = definition.members.iter();
                members.any(|(name, params)| name.is_empty() && params.is_empty())
            }),
        };
        let mut constructors = decl.members.iter().filter_map(|member| match member {
            Member::Constructor(_, function) => Some(function),
            _ => None,
        });
        let is_implicit = |function: &ast::Function| constructor_call(function).is_none();
        let needs_it = self.classes[index].constructors.is_empty() || constructors.any(is_implicit);
        if needs_it && !accepts_nothing {
            let message = format!("{} has no constructor without parameters", above.name());
            return invalid(message, decl.name_span);
        }
        Ok(())
    }

    pub(crate) fn class_code(&mut self, index: usize, decl: &ast::Class) -> Result<()> {
        let saved = self.enter(index, false, Parent::Initializer(index));
        let result = self.add_code(index, decl);
        self.leave(saved);
        result
    }

    fn add_code(&mut self, index: usize, decl: &ast::Class) -> Result<()> {
        self.initializers(index, decl)?;
        let constructors = decl.members.iter().filter_map(|member| match member {
            Member::Constructor(_, function) => Some(function),
            _ => None,
        });
        for (number, function) in constructors.enumerate() {
            self.current = Parent::Initializer(index);
            self.context.is_static = false;
            self.context.initializes = true;
            let code = self.constructor(index, function)?;
            self.classes[index].constructors[number].function = code;
        }
        self.context.initializes = false;
        let methods = decl.members.iter().filter_map(|member| match member {
            Member::Method(modifiers, function) => Some((modifiers, function)),
            _ => None,
        });
        for (number, (modifiers, function)) in methods.enumerate() {
            if function.body.is_none() {
                continue;
            }
            self.current = Parent::Method(index, number);
            self.context.is_static = modifiers.is_static;
            let span = function.name_span;
            self.context.trait_method = self.trait_fields.contains_key(&span).then_some(span);
            let code = self.function(function)?;
            self.classes[index].methods[number].function = code;
        }
        self.context.trait_method = None;
        self.static_initializers(index, decl)
    }

    fn initializers(&mut self, index: usize, decl: &ast::Class) -> Result<()> {
        self.context.initializes = true;
        self.scope = self.new_scope(&blocks_captured(decl, false));
        let mut statements = Vec::new();
        let (copied, own) = self.fields_with_values(decl, false);
        self.field_values(index, own, &mut statements)?;
        self.blocks(decl, false, &mut statements)?;
        self.field_values(index, copied, &mut statements)?;
        self.classes[index].initializer = hir::Body {
            number: 0,
            slots: self.scope.slots(),
            statements,
        };
        Ok(())
    }

    fn static_initializers(&mut self, index: usize, decl: &ast::Class) -> Result<()> {
        self.current = Parent::StaticInitializer(index);
        self.context.is_static = true;
        self.context.initializes = true;
        self.scope = self.new_scope(&blocks_captured(decl, true));
        let mut statements = Vec::new();
        // In Groovy, the final fields of traits come between the fields and the
        // blocks of a class, in reverse, but before everything in an enum.
        let (copied, own) = self.fields_with_values(decl, true);
        let (mut finals, others): (Vec<_>, Vec<_>) =
            copied.into_iter().partition(|(is_final, ..)| *is_final);
        finals.reverse();
        if decl.kind == ClassKind::Enum {
            self.field_values(index, std::mem::take(&mut finals), &mut statements)?;
        }
        for (number, constant) in decl.constants.iter().enumerate() {
            let span = constant.span;
            let args = self.expressions(&constant.args)?;
            let class = match &constant.body {
                Some(body) => {
                    let above = (self.classes[index].class, span);
                    let class = self.anonymous_class(body, Some(above), &[])?;
                    self.classes[class].class
                }
                None => self.classes[index].class,
            };
            let kind = ExprKind::New {
                class,
                args,
                outer: None,
                constant: Some((constant.name.clone(), number as i32)),
            };
            let field = Variable::Static(index, number, class);
            let value = Box::new(Expr { kind, span });
            statements.push(Stmt::Expr(Expr {
                kind: ExprKind::Assign(field, value),
                span,
            }));
        }
        self.field_values(index, own, &mut statements)?;
        self.field_values(index, finals, &mut statements)?;
        self.blocks(decl, true, &mut statements)?;
        self.field_values(index, others, &mut statements)?;
        self.classes[index].static_initializer = hir::Body {
            number: 0,
            slots: self.scope.slots(),
            statements,
        };
        Ok(())
    }

    /// The fields that are declared with a value: those that come from traits,
    /// and the others.
    fn fields_with_values<'d>(
        &self,
        decl: &'d ast::Class,
        of_class: bool,
    ) -> (Vec<FirstValue<'d>>, Vec<FirstValue<'d>>) {
        let fields = decl.members.iter().filter_map(|member| match member {
            Member::Field {
                modifiers,
                variable,
                ..
            } => {
                let is_static = modifiers.is_static || decl.kind == ClassKind::Interface;
                let value = variable.value.as_ref()?;
                (is_static == of_class).then_some((modifiers.is_final, variable, value))
            }
            _ => None,
        });
        fields.partition(|(_, variable, _)| self.trait_fields.contains_key(&variable.span))
    }

    /// Gives fields their first values.
    fn field_values(
        &mut self,
        index: usize,
        fields: Vec<FirstValue<'_>>,
        out: &mut Vec<Stmt>,
    ) -> Result<()> {
        for (_, variable, value) in fields {
            let Some((field, _)) = self.own_field(index, &variable.name) else {
                return invalid("this field does not exist", variable.span);
            };
            let value = self.expression(value)?;
            let span = variable.span.to(value.span);
            let kind = ExprKind::Assign(field, Box::new(value));
            out.push(Stmt::Expr(Expr { kind, span }));
        }
        Ok(())
    }

    /// Resolves the initializer blocks.
    fn blocks(&mut self, decl: &ast::Class, of_class: bool, out: &mut Vec<Stmt>) -> Result<()> {
        for member in &decl.members {
            if let Member::Initializer {
                is_static, body, ..
            } = member
                && *is_static == of_class
            {
                let mark = self.scope.open();
                let body = self.statements(body)?;
                self.scope.close(&mark);
                out.push(Stmt::Block(body));
            }
        }
        Ok(())
    }

    /// Resolves a constructor, which always starts by calling another one.
    fn constructor(&mut self, index: usize, function: &ast::Function) -> Result<hir::Function> {
        let call = constructor_call(function);
        if let Some((ast::ExprKind::CallConstructor { is_super: true, .. }, span)) = call
            && self.infos[index].kind == ClassKind::Enum
        {
            return invalid("the constructor of an enum cannot call `super`", span);
        }
        self.returns = hir::Returns::Void;
        self.scope = self.new_scope(&function.captured);
        let params = self.params(&function.params)?;
        let body = function.body.as_deref().unwrap_or_default();
        let (call, body) = match call {
            Some((ast::ExprKind::CallConstructor { is_super, args }, span)) => {
                // There is no object yet.
                self.context.is_static = true;
                let args = self.expressions(args);
                self.context.is_static = false;
                let kind = ExprKind::CallConstructor {
                    is_super: *is_super,
                    args: args?,
                };
                (Expr { kind, span }, &body[1..])
            }
            _ => {
                let kind = ExprKind::CallConstructor {
                    is_super: true,
                    args: Vec::new(),
                };
                let span = function.name_span;
                (Expr { kind, span }, body)
            }
        };
        let mut statements = vec![Stmt::Expr(call)];
        statements.extend(self.statements(body)?);
        Ok(hir::Function {
            class: Some(index),
            is_private: false,
            name: function.name.clone(),
            params,
            overloads: overloads(&function.params),
            returns: hir::Returns::Void,
            body: hir::Body {
                number: 0,
                slots: self.scope.slots(),
                statements,
            },
        })
    }

    /// Resolves a class without a name and returns its number.
    fn anonymous_class(
        &mut self,
        body: &ast::Class,
        superclass: Option<(Class, Span)>,
        interfaces: &[(Class, Span)],
    ) -> Result<usize> {
        let index = self.add_class(body, self.context.class, false);
        self.infos[index].state = State::Busy;
        self.create(index, superclass, interfaces)?;
        self.members(index, body)?;
        for name in &body.names {
            if let Some(local) = self.scope.find(name)
                && let Variable::Shared(slot, class) = local.variable
                && !self.has_member(index, name, false)
            {
                let is_final = local.is_final;
                self.classes[index].captures.push(slot);
                let captured = (name.clone(), class, is_final);
                self.infos[index].captured.push(captured);
            }
        }
        self.class_code(index, body)?;
        Ok(index)
    }

    /// `new Type(args)`, or with a body
    pub(crate) fn creation(
        &mut self,
        ty: &ast::TypeRef,
        args: &[ast::Expr],
        body: Option<&ast::Class>,
        span: Span,
    ) -> Result<ExprKind> {
        let mut class = self.class(Some(ty))?;
        // Closures in the arguments get their numbers first.
        let mut args = crate::expression::check_arguments(self.expressions(args)?)?;
        if let Some(body) = body {
            if self.is_trait(class) {
                return unsupported("anonymous classes of traits", ty.span);
            }
            let above = (class, ty.span);
            let index = if class.is_interface() {
                self.anonymous_class(body, None, &[above])?
            } else {
                self.anonymous_class(body, Some(above), &[])?
            };
            let kind = match self.context.class {
                _ if self.has_object(class).is_some() => {
                    ExprKind::Outer(self.has_object(class).unwrap_or(class))
                }
                _ => ExprKind::This,
            };
            class = self.classes[index].class;
            return Ok(ExprKind::New {
                class,
                args,
                outer: Some(Box::new(Expr { kind, span })),
                constant: None,
            });
        }
        if class.is_primitive() || class.is_enum() {
            let message = format!("objects of {} cannot be created", class.name());
            return invalid(message, ty.span);
        }
        let Some(index) = class.index() else {
            if class.is_interface() || class.definition().is_some() && class.is_abstract() {
                let message = format!("{} is abstract", class.name());
                return invalid(message, ty.span);
            }
            return Ok(ExprKind::New {
                class,
                args,
                outer: None,
                constant: None,
            });
        };
        if class.is_abstract() {
            return invalid(format!("{} is abstract", class.name()), ty.span);
        }
        let outer = if self.infos[index].is_static {
            None
        } else if let Some(outer) = self.has_object(class) {
            let kind = ExprKind::Outer(outer);
            Some(Box::new(Expr { kind, span }))
        } else if args.is_empty() {
            return invalid("this class needs an object of the class around it", ty.span);
        } else {
            Some(Box::new(args.remove(0)))
        };
        Ok(ExprKind::New {
            class,
            args,
            outer,
            constant: None,
        })
    }

    /// For an inner class, the class around it if the code has an object of
    /// that.
    fn has_object(&self, class: Class) -> Option<Class> {
        let info = &self.infos[class.index()?];
        if info.is_static {
            return None;
        }
        let outer = self.classes[info.outer?].class;
        if self.context.is_static && !matches!(self.current, Parent::Closure(_)) {
            return None;
        }
        let mut at = self.context.class;
        while let Some(index) = at {
            if self.classes[index].class.extends(outer) {
                return Some(outer);
            }
            let info = &self.infos[index];
            at = info.outer.filter(|_| !info.is_static);
        }
        None
    }

    /// `Outer.this`
    pub(crate) fn outer_this(&self, ty: &ast::TypeRef) -> Result<ExprKind> {
        let class = self.class(Some(ty))?;
        let mut at = self.context.class.filter(|_| !self.context.is_static);
        while let Some(index) = at {
            if self.classes[index].class == class {
                return Ok(ExprKind::Outer(class));
            }
            let info = &self.infos[index];
            at = info.outer.filter(|_| !info.is_static);
        }
        invalid(format!("there is no object of {} here", ty.name), ty.span)
    }

    pub(crate) fn is_trait(&self, class: Class) -> bool {
        class
            .index()
            .is_some_and(|index| self.infos[index].is_trait)
    }

    /// Finds a class by the name that the code uses for it.
    pub(crate) fn find_class(&self, name: &str) -> Option<Class> {
        if let Some(element) = name.strip_suffix("[]") {
            return self.find_class(element)?.array_of();
        }
        let mut params = self.type_params.iter().rev();
        if let Some((_, class)) = params.find(|(param, _)| param == name) {
            return Some(*class);
        }
        Some(match self.lookup(name)? {
            Found::Own(index) => self.classes[index].class,
            Found::Library(class) => class,
        })
    }

    /// Finds `Outer.Inner` by the name that the code uses for `Outer`.
    fn nested_in_library(&self, name: &str) -> Option<Class> {
        let (outer, inner) = name.rsplit_once('.')?;
        let outer = self.find_class(outer)?;
        let name = format!("{}.{inner}", outer.name());
        if outer.is_java() {
            self.imports.find_java(&name)
        } else {
            Class::find(&name)
        }
    }

    fn lookup(&self, name: &str) -> Option<Found> {
        let mut parts = name.split('.');
        let first = parts.next()?;
        let mut found = None;
        let mut at = self.context.class;
        while let Some(index) = at {
            let info = &self.infos[index];
            found = if info.name == first {
                Some(index)
            } else {
                self.nested(self.classes[index].class, Some(index), first)
            };
            if found.is_some() {
                break;
            }
            at = info.outer;
        }
        let top = |info: &Info| info.outer.is_none() && !first.is_empty() && info.name == first;
        found = found.or_else(|| self.infos.iter().rposition(top));
        for part in parts {
            found =
                found.and_then(|index| self.nested(self.classes[index].class, Some(index), part));
        }
        match found {
            Some(index) => Some(Found::Own(index)),
            None => self
                .imports
                .find(name)
                .or_else(|| self.imports.find_built_in(name))
                .or_else(|| self.imports.find_in_library(name))
                .or_else(|| self.nested_in_library(name))
                .map(Found::Library),
        }
    }

    /// Finds a class in another one or in those that it extends.
    fn nested(&self, class: Class, index: Option<usize>, name: &str) -> Option<usize> {
        let index = index.or(class.index());
        let is_it = |info: &Info| index.is_some() && info.outer == index && info.name == name;
        if let Some(found) = self.infos.iter().rposition(is_it) {
            return Some(found);
        }
        let above = class.superclass().into_iter();
        let mut above = above.chain(class.interfaces().iter().copied());
        above.find_map(|class| self.nested(class, None, name))
    }

    /// A field that this very class declares, and whether it is final.
    pub(crate) fn own_field(&self, index: usize, name: &str) -> Option<(Variable, bool)> {
        let code = &self.classes[index];
        let named = |field: &&Field| field.owner == Some(index) && field.name == name;
        if let Some(slot) = code.statics.iter().position(|field| named(&field)) {
            let field = &code.statics[slot];
            return Some((Variable::Static(index, slot, field.class), field.is_final));
        }
        let slot = code.fields.iter().position(|field| named(&field))?;
        let field = &code.fields[slot];
        Some((Variable::Field(slot, field.class), field.is_final))
    }

    /// The type of the field that a name stands for in the code of a class.
    /// Groovy does not know those of traits there.
    pub(crate) fn member_class(&self, name: &str) -> Option<Class> {
        if self.context.trait_method.is_some() {
            return None;
        }
        for index in self.enclosing_classes() {
            let class = self.classes[index].class;
            if self.is_trait(class) {
                return None;
            }
            if let Some((Variable::Field(_, class) | Variable::Static(_, _, class), _)) =
                self.own_field(index, name)
            {
                return Some(class);
            }
            let mut above = Vec::new();
            superclasses(class, &mut above);
            let inherited = above.iter().filter_map(|class| {
                let other = class.index()?;
                let code = &self.classes[other];
                code.fields.iter().chain(&code.statics).find(|field| {
                    field.name == name
                        && field.owner == Some(other)
                        && (field.is_property || field.visibility != Visibility::Private)
                })
            });
            if let Some(field) = inherited.map(|field| field.class).next() {
                return Some(field);
            }
        }
        None
    }

    /// Whether a class has a property with this name, its superclasses
    /// included.
    pub(crate) fn has_member(&self, index: usize, name: &str, only_static: bool) -> bool {
        let code = &self.classes[index];
        let getters = ["get", "is"].map(|prefix| format!("{prefix}{}", capitalized(name)));
        let mut above = Vec::new();
        superclasses(code.class, &mut above);
        let own = std::iter::once(code.class).chain(above);
        for class in own {
            let Some(other) = class.index() else {
                if !only_static && class != Class::Object && has_property(class, name) {
                    return true;
                }
                continue;
            };
            let visible = |field: &&Field| {
                field.name == name
                    && (field.visibility != Visibility::Private || field.owner == Some(index))
            };
            let code = &self.classes[other];
            if code.statics.iter().any(|field| visible(&field))
                || (!only_static && code.fields.iter().any(|field| visible(&field)))
                || code.methods.iter().any(|method| {
                    getters.contains(&method.function.name)
                        && method.function.overloads.iter().any(Vec::is_empty)
                        && (method.is_static || !only_static)
                })
            {
                return true;
            }
        }
        false
    }

    /// The class whose static method a call without a receiver means, if a
    /// subclass hides that method. Groovy chooses it when it compiles the call,
    /// so the class of the object does not matter.
    pub(crate) fn hidden_static(&self, name: &str, args: &[Expr]) -> Option<Class> {
        let is_spread = args
            .iter()
            .any(|arg| matches!(arg.kind, ExprKind::Spread(_)));
        let accepts = |method: &&hir::Method| {
            method.function.name == name && (is_spread || could_take(&method.function, args.len()))
        };
        for index in self.enclosing_classes() {
            let class = self.classes[index].class;
            let mut own = vec![class];
            superclasses(class, &mut own);
            let own = own.iter().filter_map(|class| class.index());
            let mut found =
                own.flat_map(|index| self.classes[index].methods.iter().filter(accepts));
            if let Some(first) = found.next() {
                let is_hidden = self.classes.iter().any(|other| {
                    other.class != class
                        && other.class.extends(class)
                        && other
                            .methods
                            .iter()
                            .any(|method| method.function.name == name)
                });
                let is_static = first.is_static && found.all(|method| method.is_static);
                return (is_static && is_hidden && !self.infos[index].is_trait).then_some(class);
            }
        }
        None
    }

    /// Whether code without an object can use this name: a static member of
    /// the class or of one around it.
    pub(crate) fn has_static(&self, name: &str) -> bool {
        self.enclosing_classes()
            .any(|index| self.has_member(index, name, true))
    }

    /// The class whose code is being resolved and those around it, closest
    /// first.
    pub(crate) fn enclosing_classes(&self) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.context.class, |&index| self.infos[index].outer)
    }
}

/// The classes and interfaces above a class, closest first.
fn superclasses(class: Class, out: &mut Vec<Class>) {
    let above = class.superclass().into_iter();
    for class in above.chain(class.interfaces().iter().copied()) {
        if !out.contains(&class) {
            out.push(class);
            superclasses(class, out);
        }
    }
}

fn library_field(name: &str, class: Class) -> Field {
    Field {
        name: name.to_owned(),
        class,
        owner: None,
        visibility: Visibility::Private,
        is_final: true,
        is_property: false,
        is_from_trait: false,
    }
}

/// Adds the methods that a property makes, unless the class declares them.
fn add_accessors(
    index: usize,
    methods: &mut Vec<hir::Method>,
    slot: usize,
    is_static: bool,
    field: &Field,
) {
    let name = capitalized(&field.name);
    let method = |name: String, returns, params: Vec<hir::Param>, action| hir::Method {
        function: hir::Function {
            class: Some(index),
            is_private: false,
            name,
            overloads: vec![(0..params.len()).collect()],
            params,
            returns,
            body: hir::Body::default(),
        },
        visibility: Visibility::Public,
        is_static,
        is_final: false,
        is_from_trait: false,
        action,
    };
    let (get, is, set) = (
        format!("get{name}"),
        format!("is{name}"),
        format!("set{name}"),
    );
    let is_boolean = field.class == Class::PrimitiveBoolean;
    let gets = |name: &str, fits: fn(hir::Returns) -> bool| {
        methods.iter().any(|method| {
            let function = &method.function;
            function.name == name
                && function.overloads.iter().any(Vec::is_empty)
                && fits(function.returns)
        })
    };
    let has_getter = gets(&get, |returns| returns != hir::Returns::Void)
        || is_boolean
            && gets(&is, |returns| {
                returns == hir::Returns::Value(Class::PrimitiveBoolean)
            });
    let has_setter = methods.iter().any(|method| {
        method.function.name == set
            && method.is_static == is_static
            && method.function.params.len() == 1
    });
    if !has_getter {
        let returns = hir::Returns::Value(field.class);
        methods.push(method(get, returns, Vec::new(), Action::Get(slot)));
        if is_boolean {
            methods.push(method(is, returns, Vec::new(), Action::Get(slot)));
        }
    }
    if !has_setter && !field.is_final {
        let param = hir::Param {
            slot: 0,
            shared: false,
            class: field.class,
            default: None,
        };
        let returns = hir::Returns::Void;
        methods.push(method(set, returns, vec![param], Action::Set(slot)));
    }
}

fn add_method(methods: &mut Vec<hir::Method>, method: hir::Method, span: Span) -> Result<()> {
    let same = methods.iter().any(|other| {
        other.function.name == method.function.name
            && share_signature(&other.function, &method.function)
    });
    if same {
        let message = "a method with this name and these parameters already exists";
        return invalid(message, span);
    }
    methods.push(method);
    Ok(())
}

/// Whether two methods accept the same parameters in one of their variants.
pub(crate) fn share_signature(a: &hir::Function, b: &hir::Function) -> bool {
    let classes = |function: &hir::Function, used: &[usize]| -> Vec<Class> {
        used.iter()
            .map(|&param| function.params[param].class)
            .collect()
    };
    a.overloads.iter().any(|used| {
        let params = classes(a, used);
        b.overloads.iter().any(|used| classes(b, used) == params)
    })
}

fn implements(method: &hir::Method, demand: &Demand) -> bool {
    method.function.name == demand.name
        && method.action != Action::Abstract
        && !method.is_static
        && method.visibility != Visibility::Private
        && method.function.overloads.iter().any(|used| {
            let params = used
                .iter()
                .map(|&param| method.function.params[param].class);
            if demand.is_generic {
                used.len() == demand.params.len()
            } else {
                params.eq(demand.params.iter().copied())
            }
        })
}

/// The abstract methods of an interface of a library.
fn library_demands(class: Class, out: &mut Vec<Demand>) {
    let mut add = |name: &str, count: usize| {
        out.push(Demand {
            name: name.to_owned(),
            params: vec![Class::Object; count],
            is_generic: true,
        });
    };
    match class {
        Class::Comparable => add("compareTo", 1),
        Class::Iterable => add("iterator", 0),
        _ if class.is_interface() => {
            if let Some(definition) = class.definition() {
                for (name, params) in &definition.members {
                    add(name, params.len());
                }
                for above in class.interfaces() {
                    library_demands(*above, out);
                }
            }
        }
        _ => {}
    }
}

/// What a method of a library that classes often replace returns.
fn library_method(class: Class, name: &str, params: &[Class]) -> Option<hir::Returns> {
    use hir::Returns::{Value, Void};

    let throwable = || Class::find("java.lang.Throwable").map(Value);
    Some(match (class.name(), name, params) {
        ("java.lang.Object", "toString", []) => Value(Class::String),
        ("java.lang.Object", "equals", [Class::Object]) => Value(Class::PrimitiveBoolean),
        ("java.lang.Object", "hashCode", []) => Value(Class::PrimitiveInt),
        ("java.lang.Comparable" | "java.lang.Enum", "compareTo", [_]) => Value(Class::PrimitiveInt),
        ("java.lang.Iterable", "iterator", []) => Value(Class::iterator()),
        ("java.util.Comparator", "compare", [_, _]) => Value(Class::PrimitiveInt),
        ("java.util.Iterator", "hasNext", []) => Value(Class::PrimitiveBoolean),
        ("java.util.Iterator", "next", []) => Value(Class::Object),
        ("java.util.function.Predicate", "test", [_]) => Value(Class::PrimitiveBoolean),
        ("java.util.function.Consumer", "accept", [_])
        | ("java.lang.Runnable", "run", [])
        | ("java.lang.AutoCloseable" | "java.io.Closeable", "close", []) => Void,
        ("java.lang.Throwable", "getMessage" | "getLocalizedMessage", []) => Value(Class::String),
        ("java.lang.Throwable", "getCause", []) => return throwable(),
        _ => return None,
    })
}

fn is_final_in_library(class: Class, name: &str) -> bool {
    class.is_enum() && matches!(name, "equals" | "hashCode" | "compareTo")
}

/// Checks that a method returns something that fits the method it replaces.
fn check_returns(new: hir::Returns, old: hir::Returns, name: &str, span: Span) -> Result<()> {
    let fits = match (new, old) {
        (hir::Returns::Value(new), hir::Returns::Value(old)) => {
            new == old || (!new.is_primitive() && !old.is_primitive() && new.extends(old))
        }
        (new, old) => new == old,
    };
    if fits {
        return Ok(());
    }
    let message = format!("{name}() returns something else than the method that it replaces");
    invalid(message, span)
}

/// Whether Groovy calls a method with these parameters on its own in a way
/// that this implementation does not.
fn is_hook(name: &str, params: &[Class], is_static: bool) -> bool {
    use Class::{Object, String};
    let is_supported = matches!(
        (name, params),
        ("get" | "getProperty" | "propertyMissing", [String])
            | (
                "set" | "setProperty" | "propertyMissing" | "invokeMethod" | "methodMissing",
                [String, Object]
            )
    );
    if is_supported {
        return is_static;
    }
    matches!(
        (name, params),
        ("getProperty", [Object])
            | ("set", [String, _])
            | ("propertyMissing" | "methodMissing", _)
            | ("$static_propertyMissing" | "$static_methodMissing", _)
            | ("getMetaClass", [])
            | ("setMetaClass", [_])
            | ("finalize", [])
    )
}

/// The call of another constructor at the start of a constructor.
fn constructor_call(function: &ast::Function) -> Option<(&ast::ExprKind, Span)> {
    match function.body.as_deref()?.first()?.kind {
        ast::StmtKind::Expr(ref expr)
            if matches!(expr.kind, ast::ExprKind::CallConstructor { .. }) =>
        {
            Some((&expr.kind, expr.span))
        }
        _ => None,
    }
}

/// The names that closures in the initializer blocks use.
fn blocks_captured(decl: &ast::Class, of_class: bool) -> std::collections::BTreeSet<String> {
    let mut names = std::collections::BTreeSet::new();
    for member in &decl.members {
        if let Member::Initializer {
            is_static,
            captured,
            ..
        } = member
            && *is_static == of_class
        {
            names.extend(captured.iter().cloned());
        }
    }
    names
}
