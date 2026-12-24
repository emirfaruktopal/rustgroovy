//! Records, `@Canonical` and `@Immutable`. As in Groovy's compiler, they add members to
//! their class before the rest of the code is checked. The members do what
//! Groovy's do, in the order that Groovy does it.

use rustgroovy_ast::{
    self as ast, Access, Annotation, BinaryOp, ClassKind, Declaration, Expr, ExprKind, Function,
    Literal, Member, Modifiers, Param, Record, Stmt, StmtKind, TypeRef, UnaryOp, Variable,
    Visibility,
};
use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_runtime::{capitalized, decapitalized};

use crate::Result;
use to_string::Options;

mod to_string;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Transform {
    Canonical,
    Immutable,
}

/// Adds the members that the annotations of the classes ask for. `imports`
/// are those of the script so far.
pub(crate) fn expand(
    classes: &[ast::Class],
    imports: &[&str],
    is_trait: impl Fn(&str) -> bool,
) -> Result<Vec<ast::Class>> {
    let found = classes
        .iter()
        .map(|class| transforms_of(class, imports))
        .collect::<Result<Vec<_>>>()?;
    let immutable: Vec<&str> = classes
        .iter()
        .zip(&found)
        .filter(|(class, found)| {
            class.kind == ClassKind::Enum
                || matches!(found.transform, Some((Transform::Immutable, _)))
        })
        .map(|(class, _)| class.name.as_str())
        // A class of the script hides the one of a library.
        .chain(IMMUTABLE.iter().copied().filter(|name| {
            let mut own = classes.iter();
            !own.any(|class| class.name == *name)
        }))
        .collect();
    let mut expanded = Vec::new();
    for (class, found) in classes.iter().zip(found) {
        let has_trait = class.interfaces.iter().any(|ty| is_trait(&ty.name));
        let mut class = class.clone();
        if let Some(annotation) = found.to_string {
            let span = annotation.ty.span;
            if !matches!(class.kind, ClassKind::Class | ClassKind::Enum) {
                return unsupported("@ToString on this kind of class", span);
            }
            if has_trait {
                return unsupported("@ToString with traits", span);
            }
            let options = Options::new(annotation)?;
            let writer = Writer {
                class: &class,
                classes,
                span,
            };
            let text = writer.to_string(&options)?;
            if !writer.declares("toString", 0) {
                class.members.push(text);
            }
        }
        let Some((transform, span)) = found.transform else {
            expanded.push(class);
            continue;
        };
        if class.kind != ClassKind::Class {
            return unsupported("@Canonical and @Immutable on this kind of class", span);
        }
        if has_trait {
            return unsupported("@Canonical and @Immutable with traits", span);
        }
        let writer = Writer {
            class: &class,
            classes,
            span,
        };
        expanded.push(match transform {
            Transform::Canonical => writer.canonical()?,
            Transform::Immutable => writer.immutable(&immutable)?,
        });
    }
    Ok(expanded)
}

/// The classes with the members that records have. Those in other classes are
/// static.
pub(crate) fn expand_records(classes: &[ast::Class]) -> Result<Vec<ast::Class>> {
    let expand = |class: &ast::Class| {
        let mut class = class.clone();
        for member in &mut class.members {
            if let Member::Class(inner) = member {
                let is_record = inner.record.is_some();
                *inner = expand_records(std::slice::from_ref(inner))?.remove(0);
                inner.modifiers.is_static |= is_record;
            }
        }
        let Some(record) = class.record.take() else {
            return Ok(class);
        };
        let span = class.name_span;
        if let Some(annotation) = class.annotations.first() {
            return unsupported("this annotation on a record", annotation.ty.span);
        }
        Writer {
            class: &class,
            classes,
            span,
        }
        .record(&record)
    };
    classes.iter().map(expand).collect()
}

/// Refuses code in which a static compiler could choose another method than
/// this one does: it knows the types in the source instead of the values.
/// Returns whether there is static code.
pub(crate) fn check_static_code(script: &ast::Script, imports: &[&str]) -> Result<bool> {
    let mut place = None;
    for annotation in &script.compilation {
        let name = annotation.name.as_str();
        if let Some(name) = name.strip_prefix("groovy.transform.") {
            if name == "CompileStatic" {
                place = Some(annotation.span);
            }
            continue;
        }
        check_imported(name, imports, annotation.span)?;
        if name == "CompileStatic" {
            place = Some(annotation.span);
        }
    }
    let mut classes = Vec::new();
    let mut waiting: Vec<&ast::Class> = script.classes.iter().collect();
    while let Some(class) = waiting.pop() {
        classes.push(class);
        waiting.extend(class.members.iter().filter_map(|member| match member {
            Member::Class(inner) => Some(inner),
            _ => None,
        }));
        // The code of records is always static.
        let has_code = |member: &Member| !matches!(member, Member::Class(_) | Member::Field { .. });
        if class.record.is_some() && class.members.iter().any(has_code) {
            place = place.or(Some(class.name_span));
        }
    }
    let Some(span) = place else {
        return Ok(false);
    };
    let refuse = |found: &[&Function]| {
        let differ = found.iter().enumerate().any(|(at, a)| {
            let mut others = found[..at].iter();
            others.any(|b| a.name == b.name && overlap(a, b))
        });
        match differ {
            true => unsupported(
                "static code in a script with methods for several types",
                span,
            ),
            false => Ok(()),
        }
    };
    refuse(&script.functions.iter().collect::<Vec<_>>())?;
    for class in &classes {
        let mut found = Vec::new();
        let mut above = vec![*class];
        let mut seen: Vec<&str> = Vec::new();
        while let Some(class) = above.pop() {
            if seen.contains(&class.name.as_str()) {
                continue;
            }
            let is_first = seen.is_empty();
            seen.push(&class.name);
            found.extend(class.members.iter().filter_map(|member| match member {
                Member::Method(_, function) => Some(function),
                Member::Constructor(_, function) if is_first => Some(function),
                _ => None,
            }));
            let types = class.superclass.iter().chain(&class.interfaces);
            above.extend(types.flat_map(|ty| classes.iter().filter(|c| c.name == ty.name)));
        }
        refuse(&found)?;
    }
    Ok(true)
}

/// Whether a call could reach both methods, which take different types.
fn overlap(a: &Function, b: &Function) -> bool {
    let types = |function: &Function| -> Vec<Option<String>> {
        let params = function.params.iter();
        params
            .map(|param| param.ty.as_ref().map(|ty| ty.name.clone()))
            .collect()
    };
    let least = |function: &Function| {
        let params = function.params.iter();
        params.filter(|param| param.default.is_none()).count()
    };
    let (first, second) = (types(a), types(b));
    let is_rest = |types: &[Option<String>]| {
        let last = types.last().and_then(Option::as_ref);
        last.is_some_and(|name| name.ends_with("[]"))
    };
    if is_rest(&first) || is_rest(&second) {
        return first != second;
    }
    let most = first.len().min(second.len());
    least(a).max(least(b)) <= most && first[..most] != second[..most]
}

pub(crate) fn check_imported(name: &str, imports: &[&str], span: Span) -> Result<()> {
    let imported = imports.iter().any(|import| {
        *import == "groovy.transform.*" || import.strip_prefix("groovy.transform.") == Some(name)
    });
    if imported {
        return Ok(());
    }
    let message = format!("unable to resolve class {name} for annotation");
    Err(Diagnostic::invalid(message, span))
}

/// The annotations of a class that add members.
#[derive(Default)]
struct Found<'c> {
    transform: Option<(Transform, Span)>,
    to_string: Option<&'c Annotation>,
}

fn transforms_of<'c>(class: &'c ast::Class, imports: &[&str]) -> Result<Found<'c>> {
    let mut found = Found::default();
    for annotation in &class.annotations {
        let span = annotation.ty.span;
        let name = match annotation.ty.name.strip_prefix("groovy.transform.") {
            Some(name) => name,
            None => {
                let name = annotation.ty.name.as_str();
                if matches!(name, "Canonical" | "Immutable" | "ToString") {
                    check_imported(name, imports, span)?;
                }
                name
            }
        };
        let is_first = match name {
            "Canonical" => found
                .transform
                .replace((Transform::Canonical, span))
                .is_none(),
            "Immutable" => found
                .transform
                .replace((Transform::Immutable, span))
                .is_none(),
            "ToString" => found.to_string.replace(annotation).is_none(),
            _ => return unsupported("annotations", span),
        };
        if !is_first {
            return unsupported("these annotations together on a class", span);
        }
    }
    Ok(found)
}

/// A property of the class, which the members use through its getter.
struct Property<'c> {
    name: &'c str,
    ty: Option<&'c TypeRef>,
    value: Option<&'c Expr>,
    getter: String,
}

/// Writes the members of a class, all at the place of its annotation.
struct Writer<'c> {
    class: &'c ast::Class,
    /// The classes around it, which it may name.
    classes: &'c [ast::Class],
    span: Span,
}

impl<'c> Writer<'c> {
    fn canonical(&self) -> Result<ast::Class> {
        let properties = self.properties();
        let mut class = self.class.clone();
        if self.first_constructor().is_none() {
            let params = properties.iter().map(|property| {
                let default = property.value.cloned();
                let default = default.unwrap_or_else(|| self.zero(property.ty));
                self.param(property.ty.cloned(), property.name, Some(default))
            });
            class
                .members
                .push(self.constructor(params.collect(), self.set_all(&properties)));
            // If the first property could hold a map, Groovy adds a constructor
            // that takes a single map as the names of the properties instead.
            if let Some(first) = properties.first()
                && takes_map(first.ty)
            {
                let known = self.known_names(self.classes)?;
                let mut body: Vec<_> = properties
                    .iter()
                    .map(|property| {
                        let set = self.set(property.name, self.get_argument(property.name));
                        self.when(self.has_argument(property.name), set)
                    })
                    .collect();
                body.push(self.check_names(&known));
                let param = self.param(Some(self.ty("LinkedHashMap")), "args", None);
                class.members.push(self.constructor(vec![param], body));
            }
        }
        class.members.extend(self.object_methods(&properties)?);
        Ok(class)
    }

    fn record(&self, record: &Record) -> Result<ast::Class> {
        let mut class = self.class.clone();
        class.modifiers.is_final = true;
        for member in &class.members {
            let span = match member {
                Member::Field {
                    modifiers,
                    variable,
                    ..
                } if !modifiers.is_static => variable.span,
                Member::Initializer {
                    is_static: false, ..
                } => self.span,
                _ => continue,
            };
            let message = "Instance field is not allowed in `record`";
            return Err(Diagnostic::invalid(message, span));
        }
        let components = &record.components;
        if let [only] = &components[..]
            && let Some("HashMap" | "AbstractMap") = only.ty.as_ref().map(simple_name)
        {
            return unsupported("a record with only a component of this type", only.span);
        }
        for component in components {
            // Groovy's own methods of records replace these accessors.
            if matches!(
                component.name.as_str(),
                "getClass" | "hashCode" | "size" | "toList" | "toMap" | "toString"
            ) {
                let feature = format!("a component of a record with the name {}", component.name);
                return unsupported(&feature, component.span);
            }
            let getters =
                ["get", "is"].map(|prefix| prefix.to_owned() + &capitalized(&component.name));
            if getters.iter().any(|getter| self.declares(getter, 0)) {
                let feature = "a getter for a component of a record";
                return unsupported(feature, component.span);
            }
            // Outside of the record, `object.name` calls `name()`.
            let own_accessor = self.declares(&component.name, 0);
            let visibility = match own_accessor {
                true => Visibility::Private,
                false => Visibility::Public,
            };
            class.members.push(Member::Field {
                modifiers: Modifiers {
                    visibility: Some(visibility),
                    is_final: true,
                    ..Modifiers::default()
                },
                ty: component.ty.clone(),
                variable: Variable {
                    name: component.name.clone(),
                    span: component.span,
                    value: None,
                },
            });
            let (name, value) = match own_accessor {
                true => (&getters[0], self.call(None, &component.name, Vec::new())),
                false => (&component.name, self.component(component)),
            };
            let accessor = self.function(
                name,
                component.ty.clone(),
                Vec::new(),
                vec![self.ret(value)],
            );
            class
                .members
                .push(Member::Method(Modifiers::default(), accessor));
        }
        self.record_constructors(record, &mut class.members)?;
        self.record_methods(components, &mut class.members);
        Ok(class)
    }

    fn record_constructors(&self, record: &Record, members: &mut Vec<Member>) -> Result<()> {
        let components = &record.components;
        let types = |params: &[Param]| -> Vec<String> {
            let name = |param: &Param| param.ty.as_ref().map_or("Object", simple_name).to_owned();
            params.iter().map(name).collect()
        };
        for member in &self.class.members {
            let Member::Constructor(_, function) = member else {
                continue;
            };
            if types(&function.params) == types(components) {
                if record.compact.is_some() || components.iter().any(|c| c.default.is_some()) {
                    let feature = "two constructors for the components of a record";
                    return unsupported(feature, function.name_span);
                }
                return Ok(());
            }
            if types(&function.params) == ["Map"] {
                let feature = "a constructor for a map in a record";
                return unsupported(feature, function.name_span);
            }
        }
        let set = |component: &Param| self.set(&component.name, self.name(&component.name));
        let (mut body, captured) = record.compact.clone().unwrap_or_default();
        body.extend(components.iter().map(set));
        let mut constructor = self.constructor(components.clone(), body);
        if let Member::Constructor(_, function) = &mut constructor {
            function.captured.extend(captured);
        }
        members.push(constructor);
        if types(components) == ["Map"] {
            return Ok(());
        }
        let names = components.iter().map(|c| self.string(&c.name)).collect();
        let names = self.expr(ExprKind::List(names));
        // Groovy adds the same constructor as for `@Canonical`.
        let first = components.first();
        if first.is_some_and(|first| takes_map(first.ty.as_ref())) {
            let mut body = Vec::new();
            for component in components {
                let default = component.default.clone();
                let default = default.unwrap_or_else(|| self.zero(component.ty.as_ref()));
                let value = self.pick(
                    self.has_argument(&component.name),
                    self.get_argument(&component.name),
                    default,
                );
                body.push(self.set(&component.name, value));
            }
            let message = self.string("Unknown named argument: ");
            let message = self.binary(BinaryOp::Add, message, self.name("key"));
            let error = self.error("IllegalArgumentException", message);
            body.push(self.check_keys(names, error));
            let param = self.param(Some(self.ty("LinkedHashMap")), "args", None);
            members.push(self.constructor(vec![param], body));
            return Ok(());
        }
        let shown: Vec<_> = components.iter().map(|c| c.name.as_str()).collect();
        let after = format!(". Expression: [{}].contains(namedArgKey)", shown.join(", "));
        let message = self.string("Unrecognized namedArgKey: ");
        let message = self.binary(BinaryOp::Add, message, self.name("key"));
        let message = self.binary(BinaryOp::Add, message, self.string(&after));
        let check = self.check_keys(names, self.error("AssertionError", message));
        let mut args = Vec::new();
        for (number, component) in components.iter().enumerate() {
            let name = &component.name;
            let missing = match &component.default {
                Some(default) => vec![self.stmt(StmtKind::Yield(default.clone()))],
                None => {
                    let before = format!("Missing required named argument '{name}'. Keys found: ");
                    let keys = self.call(Some(self.name("args")), "keySet", Vec::new());
                    let after = format!(". Expression: __namedArgs.containsKey({name})");
                    let message = self.binary(BinaryOp::Add, self.string(&before), keys);
                    let message = self.binary(BinaryOp::Add, message, self.string(&after));
                    vec![self.error("AssertionError", message)]
                }
            };
            let argument = self.get_argument(name);
            let argument = match &component.ty {
                Some(ty) => self.expr(ExprKind::Cast(ty.clone(), Box::new(argument))),
                None => argument,
            };
            let value = self.either(
                self.has_argument(name),
                vec![self.stmt(StmtKind::Yield(argument))],
                missing,
            );
            // All of this has to happen before the other constructor starts.
            args.push(match number + 1 == components.len() {
                true => self.either(
                    self.boolean(true),
                    vec![
                        self.stmt(StmtKind::Declare(Declaration {
                            ty: None,
                            is_final: false,
                            variables: vec![self.variable("last", value)],
                        })),
                        check.clone(),
                        self.stmt(StmtKind::Yield(self.name("last"))),
                    ],
                    vec![self.stmt(StmtKind::Yield(self.null()))],
                ),
                false => value,
            });
        }
        let body = match args.is_empty() {
            true => vec![check],
            false => vec![self.statement(self.expr(ExprKind::CallConstructor {
                is_super: false,
                args,
            }))],
        };
        let param = self.param(Some(self.ty("Map")), "args", None);
        members.push(self.constructor(vec![param], body));
        Ok(())
    }

    /// The methods that every record has, except for those that it declares.
    fn record_methods(&self, components: &[Param], members: &mut Vec<Member>) {
        let declares = |name: &str, params: usize| {
            self.declares(name, params) || params == 0 && components.iter().any(|c| c.name == name)
        };
        let accessor = |component: &Param| self.call(None, &component.name, Vec::new());
        let copy = |kind| self.call(Some(self.expr(kind)), "asImmutable", Vec::new());
        let is_null = |value| self.binary(BinaryOp::Equal, value, self.null());
        if !declares("toString", 0) {
            let mut text = self.string(&format!("{}[", self.class.name));
            for (number, component) in components.iter().enumerate() {
                let comma = if number > 0 { ", " } else { "" };
                let name = self.string(&format!("{comma}{}=", component.name));
                text = self.binary(BinaryOp::Add, text, name);
                let value = || self.component(component);
                let shown = self.pick(
                    is_null(value()),
                    self.string("null"),
                    self.call(
                        Some(self.name("java.lang.String")),
                        "valueOf",
                        vec![value()],
                    ),
                );
                text = self.binary(BinaryOp::Add, text, shown);
            }
            text = self.binary(BinaryOp::Add, text, self.string("]"));
            members.push(self.method("String", "toString", Vec::new(), vec![self.ret(text)]));
        }
        if !declares("hashCode", 0) {
            let mut hash = self.int(0);
            for component in components {
                let value = || self.component(component);
                let part = self.pick(
                    is_null(value()),
                    self.int(0),
                    self.call(Some(value()), "hashCode", Vec::new()),
                );
                let shifted = self.binary(BinaryOp::Multiply, self.int(31), hash);
                hash = self.binary(BinaryOp::Add, shifted, part);
            }
            members.push(self.method("int", "hashCode", Vec::new(), vec![self.ret(hash)]));
        }
        if !declares("equals", 1) {
            let mut body = vec![self.when(self.instance_of(true), self.ret(self.boolean(false)))];
            for component in components {
                let other = self.expr(ExprKind::Attribute {
                    object: Box::new(self.name("other")),
                    name: component.name.clone(),
                    access: Access::Plain,
                });
                let equal =
                    ExprKind::JavaEquals(Box::new(self.component(component)), Box::new(other));
                body.push(self.when(self.not(self.expr(equal)), self.ret(self.boolean(false))));
            }
            body.push(self.ret(self.boolean(true)));
            let other = self.param(Some(self.ty("Object")), "other", None);
            members.push(self.method("boolean", "equals", vec![other], body));
        }
        if !declares("size", 0) {
            let size = self.int(components.len() as i32);
            members.push(self.method("int", "size", Vec::new(), vec![self.ret(size)]));
        }
        if !declares("toList", 0) {
            let list = copy(ExprKind::List(components.iter().map(accessor).collect()));
            members.push(self.method("List", "toList", Vec::new(), vec![self.ret(list)]));
        }
        if !declares("toMap", 0) {
            let entry = |c: &Param| ast::MapEntry::Pair(self.string(&c.name), accessor(c));
            let map = copy(ExprKind::Map(components.iter().map(entry).collect()));
            members.push(self.method("Map", "toMap", Vec::new(), vec![self.ret(map)]));
        }
        if !declares("getAt", 1) {
            let mut body = Vec::new();
            for (number, component) in components.iter().enumerate() {
                let index = self.int(number as i32);
                let is_this = self.binary(BinaryOp::Equal, self.name("index"), index);
                body.push(self.when(is_this, self.ret(accessor(component))));
            }
            let message = self.string("No record component with index: ");
            let message = self.binary(BinaryOp::Add, message, self.name("index"));
            body.push(self.error("IllegalArgumentException", message));
            let index = self.param(Some(self.ty("int")), "index", None);
            members.push(self.method("Object", "getAt", vec![index], body));
        }
    }

    /// The field of a component.
    fn component(&self, component: &Param) -> Expr {
        self.expr(ExprKind::Property {
            object: Box::new(self.this()),
            name: component.name.clone(),
            access: Access::Plain,
        })
    }

    /// `condition ? then : otherwise`, but the types of the results have no
    /// effect.
    fn pick(&self, condition: Expr, then: Expr, otherwise: Expr) -> Expr {
        let give = |value| vec![self.stmt(StmtKind::Yield(value))];
        self.either(condition, give(then), give(otherwise))
    }

    /// The value of one of two blocks that end with `yield` or `throw`.
    fn either(&self, condition: Expr, then: Vec<Stmt>, otherwise: Vec<Stmt>) -> Expr {
        let value = Some(self.boolean(true));
        self.expr(ExprKind::Switch {
            subject: Box::new(condition),
            cases: vec![
                ast::Case { value, body: then },
                ast::Case {
                    value: None,
                    body: otherwise,
                },
            ],
        })
    }

    /// `throw new class(message)`
    fn error(&self, class: &str, message: Expr) -> Stmt {
        let error = ExprKind::New {
            ty: self.ty(&format!("java.lang.{class}")),
            args: vec![message],
            body: None,
        };
        self.stmt(StmtKind::Throw(self.expr(error)))
    }

    fn immutable(&self, immutable: &[&str]) -> Result<ast::Class> {
        if let Some(span) = self.first_constructor() {
            let message = format!(
                "Error during ImmutableBase processing. Explicit constructors not allowed for class: {}",
                self.class.name
            );
            return Err(Diagnostic::invalid(message, span));
        }
        if let Some(superclass) = &self.class.superclass {
            return unsupported("@Immutable classes with a superclass", superclass.span);
        }
        for member in &self.class.members {
            let Member::Field {
                modifiers,
                ty,
                variable,
            } = member
            else {
                continue;
            };
            if modifiers.is_static {
                continue;
            }
            let span = variable.span;
            if modifiers.visibility.is_some() || variable.name.contains('$') {
                return unsupported("fields that are not properties in @Immutable classes", span);
            }
            if variable.value.is_some() {
                return unsupported("initial values in @Immutable classes", span);
            }
            let known = ty
                .as_ref()
                .is_some_and(|ty| immutable.contains(&simple_name(ty)));
            if !known {
                let feature = "properties of this type in @Immutable classes";
                return unsupported(feature, ty.as_ref().map_or(span, |ty| ty.span));
            }
        }
        let properties = self.properties();
        let mut class = self.class.clone();
        class.modifiers.is_final = true;
        for member in &mut class.members {
            if let Member::Field { modifiers, .. } = member
                && !modifiers.is_static
            {
                modifiers.is_final = true;
            }
        }
        // The constructor for a map of names would have the same parameter.
        let is_only_map =
            matches!(&properties[..], [only] if only.ty.map(simple_name) == Some("Map"));
        if !is_only_map {
            let params = properties
                .iter()
                .map(|property| self.param(property.ty.cloned(), property.name, None));
            let body = properties.iter().map(|property| {
                let value = self.immutable_copy(property, self.name(property.name));
                self.set(property.name, value)
            });
            class
                .members
                .push(self.constructor(params.collect(), body.collect()));
        }
        let mut body = vec![self.when(
            self.binary(BinaryOp::Equal, self.name("args"), self.null()),
            self.statement(self.assign(self.name("args"), self.expr(ExprKind::Map(Vec::new())))),
        )];
        for property in &properties {
            let value = self.pick(
                self.has_argument(property.name),
                self.immutable_copy(property, self.get_argument(property.name)),
                self.zero(property.ty),
            );
            body.push(self.set(property.name, value));
        }
        body.push(self.check_names(&self.known_names(&[])?));
        let param = self.param(Some(self.ty("Map")), "args", None);
        class.members.push(self.constructor(vec![param], body));
        if !properties.is_empty() {
            let call = ExprKind::CallConstructor {
                is_super: false,
                args: vec![self.expr(ExprKind::Map(Vec::new()))],
            };
            let body = vec![self.statement(self.expr(call))];
            class.members.push(self.constructor(Vec::new(), body));
        }
        class.members.extend(self.object_methods(&properties)?);
        Ok(class)
    }

    /// `value`, which is copied if the property is a list or map.
    fn immutable_copy(&self, property: &Property, value: Expr) -> Expr {
        match property.ty.map(simple_name) {
            Some("List" | "Map") => self.expr(ExprKind::ImmutableCopy(Box::new(value))),
            _ => value,
        }
    }

    fn properties(&self) -> Vec<Property<'c>> {
        let fields = self.class.members.iter().filter_map(|member| match member {
            Member::Field {
                modifiers,
                ty,
                variable,
            } if modifiers.visibility.is_none()
                && !modifiers.is_static
                && !variable.name.contains('$') =>
            {
                Some((ty.as_ref(), variable))
            }
            _ => None,
        });
        fields
            .map(|(ty, variable)| {
                let has = |prefix: &str| {
                    self.declares(&format!("{prefix}{}", capitalized(&variable.name)), 0)
                };
                let prefix = match ty {
                    Some(ty) if ty.name == "boolean" && (has("is") || !has("get")) => "is",
                    _ => "get",
                };
                Property {
                    name: &variable.name,
                    ty,
                    value: variable.value.as_ref(),
                    getter: format!("{prefix}{}", capitalized(&variable.name)),
                }
            })
            .collect()
    }

    /// Where the name of the first constructor of the class is.
    fn first_constructor(&self) -> Option<Span> {
        self.class.members.iter().find_map(|member| match member {
            Member::Constructor(_, function) => Some(function.name_span),
            _ => None,
        })
    }

    fn declares(&self, name: &str, params: usize) -> bool {
        self.class.members.iter().any(|member| {
            matches!(member, Member::Method(_, function)
                if function.name == name && function.params.len() == params)
        })
    }

    /// The names that Groovy's map constructors accept without setting them:
    /// fields, properties of getters and setters, `class` and `metaClass`.
    fn known_names(&self, classes: &[ast::Class]) -> Result<Vec<String>> {
        let mut names = vec!["class".to_owned(), "metaClass".to_owned()];
        let mut class = self.class;
        // At most one step for each class, which stops at a cycle.
        for _ in 0..=classes.len() {
            for member in &class.members {
                match member {
                    Member::Field { variable, .. } => names.push(variable.name.clone()),
                    Member::Method(_, function) => {
                        let name = &function.name;
                        let rest = match function.params.len() {
                            0 => name.strip_prefix("get").or_else(|| name.strip_prefix("is")),
                            1 => name.strip_prefix("set"),
                            _ => None,
                        };
                        if let Some(rest) = rest.filter(|rest| !rest.is_empty()) {
                            names.push(decapitalized(rest));
                        }
                    }
                    _ => {}
                }
            }
            let Some(superclass) = &class.superclass else {
                return Ok(names);
            };
            match classes.iter().find(|other| other.name == superclass.name) {
                Some(other) => class = other,
                None => break,
            }
        }
        let span = self
            .class
            .superclass
            .as_ref()
            .map_or(self.span, |ty| ty.span);
        unsupported("@Canonical classes with this superclass", span)
    }

    /// `toString`, `canEqual`, `equals` and `hashCode`, those that the class
    /// does not declare.
    fn object_methods(&self, properties: &[Property]) -> Result<Vec<Member>> {
        let mut methods = Vec::new();
        if !self.declares("toString", 0) {
            methods.push(self.to_string(&Options::default())?);
        }
        let other = || self.param(Some(self.ty("Object")), "other", None);
        if !self.declares("canEqual", 1) {
            let body = vec![self.ret(self.instance_of(false))];
            methods.push(self.method("boolean", "canEqual", vec![other()], body));
        }
        if !self.declares("equals", 1) {
            let is_null = self.binary(BinaryOp::Equal, self.name("other"), self.null());
            let can_equal = self.call(Some(self.name("other")), "canEqual", vec![self.this()]);
            let mut body = vec![
                self.when(is_null, self.ret(self.boolean(false))),
                self.when(
                    self.is_this(self.name("other")),
                    self.ret(self.boolean(true)),
                ),
                self.when(self.instance_of(true), self.ret(self.boolean(false))),
                self.when(self.not(can_equal), self.ret(self.boolean(false))),
            ];
            for property in properties {
                let other = self.get(Some(self.name("other")), property);
                let differs = self.binary(BinaryOp::NotEqual, self.get(None, property), other);
                body.push(self.when(differs, self.ret(self.boolean(false))));
            }
            body.push(self.ret(self.boolean(true)));
            methods.push(self.method("boolean", "equals", vec![other()], body));
        }
        if !self.declares("hashCode", 0) {
            let declaration = Declaration {
                ty: Some(self.ty("int")),
                is_final: false,
                variables: vec![self.variable("hash", self.int(127))],
            };
            let mut body = vec![self.stmt(StmtKind::Declare(declaration))];
            for property in properties {
                body.push(self.when(
                    self.not(self.is_this(self.get(None, property))),
                    self.update_hash(property),
                ));
            }
            body.push(self.ret(self.name("hash")));
            methods.push(self.method("int", "hashCode", Vec::new(), body));
        }
        Ok(methods)
    }

    /// What `HashCodeHelper.updateHash` does with the value of a property.
    fn update_hash(&self, property: &Property) -> Stmt {
        let value = || self.name("value");
        let boolean = self.pick(value(), self.int(79), self.int(97));
        let is_boolean = self.expr(ExprKind::InstanceOf {
            value: Box::new(value()),
            ty: self.ty("Boolean"),
            negated: false,
        });
        let hash = self.call(Some(value()), "hashCode", Vec::new());
        let not_null = self.pick(is_boolean, boolean, hash);
        let part = self.pick(
            self.binary(BinaryOp::Equal, value(), self.null()),
            self.int(0),
            not_null,
        );
        let shifted = self.binary(BinaryOp::Multiply, self.name("hash"), self.int(59));
        let sum = self.binary(BinaryOp::Add, shifted, part);
        let declaration = Declaration {
            ty: None,
            is_final: false,
            variables: vec![self.variable("value", self.get(None, property))],
        };
        self.stmt(StmtKind::Block(vec![
            self.stmt(StmtKind::Declare(declaration)),
            self.statement(self.assign(self.name("hash"), sum)),
        ]))
    }

    /// Throws for a name in `args` that is not one of `known`.
    fn check_names(&self, known: &[String]) -> Stmt {
        let known = known.iter().map(|name| self.string(name)).collect();
        let error = ExprKind::New {
            ty: self.ty("MissingPropertyException"),
            args: vec![self.name("key"), self.name(&self.class.name)],
            body: None,
        };
        let error = self.stmt(StmtKind::Throw(self.expr(error)));
        self.check_keys(self.expr(ExprKind::List(known)), error)
    }

    /// Runs `error` for the first `key` in `args` that is not one of `known`.
    fn check_keys(&self, known: Expr, error: Stmt) -> Stmt {
        let check = self.when(self.binary(BinaryOp::NotIn, self.name("key"), known), error);
        self.stmt(StmtKind::ForIn {
            ty: None,
            name: "key".to_owned(),
            name_span: self.span,
            iterable: self.call(Some(self.name("args")), "keySet", Vec::new()),
            body: Box::new(check),
        })
    }

    fn set_all(&self, properties: &[Property]) -> Vec<Stmt> {
        let set = |property: &Property| self.set(property.name, self.name(property.name));
        properties.iter().map(set).collect()
    }

    /// `this.name = value`
    fn set(&self, name: &str, value: Expr) -> Stmt {
        let field = self.expr(ExprKind::Property {
            object: Box::new(self.this()),
            name: name.to_owned(),
            access: Access::Plain,
        });
        self.statement(self.assign(field, value))
    }

    fn has_argument(&self, name: &str) -> Expr {
        self.call(
            Some(self.name("args")),
            "containsKey",
            vec![self.string(name)],
        )
    }

    fn get_argument(&self, name: &str) -> Expr {
        self.call(Some(self.name("args")), "get", vec![self.string(name)])
    }

    fn get(&self, object: Option<Expr>, property: &Property) -> Expr {
        self.call(object, &property.getter, Vec::new())
    }

    fn is_this(&self, value: Expr) -> Expr {
        self.call(Some(self.this()), "is", vec![value])
    }

    fn instance_of(&self, negated: bool) -> Expr {
        self.expr(ExprKind::InstanceOf {
            value: Box::new(self.name("other")),
            ty: self.ty(&self.class.name),
            negated,
        })
    }

    /// The value of a type that Groovy leaves out.
    fn zero(&self, ty: Option<&TypeRef>) -> Expr {
        match ty.map(|ty| ty.name.as_str()) {
            Some("boolean") => self.boolean(false),
            Some("char") => self.expr(ExprKind::Cast(self.ty("char"), Box::new(self.int(0)))),
            Some("byte" | "short" | "int" | "long" | "float" | "double") => self.int(0),
            _ => self.null(),
        }
    }

    fn constructor(&self, params: Vec<Param>, body: Vec<Stmt>) -> Member {
        let mut function = self.function(&self.class.name, None, params, body);
        // Closures in default values can use the parameters before them.
        function.captured = function.params.iter().map(|p| p.name.clone()).collect();
        Member::Constructor(Modifiers::default(), function)
    }

    fn method(&self, returns: &str, name: &str, params: Vec<Param>, body: Vec<Stmt>) -> Member {
        let function = self.function(name, Some(self.ty(returns)), params, body);
        Member::Method(Modifiers::default(), function)
    }

    fn function(
        &self,
        name: &str,
        return_type: Option<TypeRef>,
        params: Vec<Param>,
        body: Vec<Stmt>,
    ) -> Function {
        Function {
            name: name.to_owned(),
            name_span: self.span,
            params,
            return_type,
            type_params: Vec::new(),
            throws: Vec::new(),
            body: Some(body),
            captured: Default::default(),
        }
    }

    fn param(&self, ty: Option<TypeRef>, name: &str, default: Option<Expr>) -> Param {
        Param {
            ty,
            is_final: false,
            name: name.to_owned(),
            span: self.span,
            default,
        }
    }

    fn variable(&self, name: &str, value: Expr) -> Variable {
        Variable {
            name: name.to_owned(),
            span: self.span,
            value: Some(value),
        }
    }

    fn ty(&self, name: &str) -> TypeRef {
        TypeRef {
            name: name.to_owned(),
            span: self.span,
        }
    }

    fn when(&self, condition: Expr, then: Stmt) -> Stmt {
        self.stmt(StmtKind::If {
            condition,
            then: Box::new(then),
            otherwise: None,
        })
    }

    fn ret(&self, value: Expr) -> Stmt {
        self.stmt(StmtKind::Return(Some(value)))
    }

    fn statement(&self, expr: Expr) -> Stmt {
        self.stmt(StmtKind::Expr(expr))
    }

    fn stmt(&self, kind: StmtKind) -> Stmt {
        Stmt {
            kind,
            span: self.span,
        }
    }

    fn assign(&self, target: Expr, value: Expr) -> Expr {
        self.expr(ExprKind::Assign {
            op: None,
            target: Box::new(target),
            value: Box::new(value),
        })
    }

    fn call(&self, target: Option<Expr>, name: &str, args: Vec<Expr>) -> Expr {
        self.expr(ExprKind::Call {
            target: target.map(Box::new),
            name: name.to_owned(),
            args,
            access: Access::Plain,
        })
    }

    fn binary(&self, op: BinaryOp, left: Expr, right: Expr) -> Expr {
        self.expr(ExprKind::Binary(op, Box::new(left), Box::new(right)))
    }

    fn not(&self, value: Expr) -> Expr {
        self.expr(ExprKind::Unary(UnaryOp::Not, Box::new(value)))
    }

    fn name(&self, name: &str) -> Expr {
        self.expr(ExprKind::Name(name.to_owned()))
    }

    fn this(&self) -> Expr {
        self.expr(ExprKind::This)
    }

    fn string(&self, text: &str) -> Expr {
        self.expr(ExprKind::Literal(Literal::String(text.to_owned())))
    }

    fn int(&self, value: i32) -> Expr {
        self.expr(ExprKind::Literal(Literal::Integer(value)))
    }

    fn boolean(&self, value: bool) -> Expr {
        self.expr(ExprKind::Literal(Literal::Boolean(value)))
    }

    fn null(&self) -> Expr {
        self.expr(ExprKind::Literal(Literal::Null))
    }

    fn expr(&self, kind: ExprKind) -> Expr {
        Expr {
            kind,
            span: self.span,
        }
    }
}

/// Whether a map could be the only argument for a parameter of this type.
fn takes_map(ty: Option<&TypeRef>) -> bool {
    ty.is_none_or(|ty| {
        let name = ty.name.rsplit('.').next().unwrap_or(&ty.name);
        matches!(name, "Object" | "Map" | "HashMap" | "AbstractMap")
    })
}

/// The types of properties that `@Immutable` takes as they are.
const IMMUTABLE: &[&str] = &[
    "boolean",
    "byte",
    "char",
    "short",
    "int",
    "long",
    "float",
    "double",
    "Boolean",
    "Byte",
    "Character",
    "Short",
    "Integer",
    "Long",
    "Float",
    "Double",
    "String",
    "BigInteger",
    "BigDecimal",
    "LocalDate",
    "LocalTime",
    "LocalDateTime",
    "Duration",
    "Period",
    "DayOfWeek",
    "Month",
    "List",
    "Map",
];

/// The name of a type without the packages of the types in [`IMMUTABLE`].
fn simple_name(ty: &TypeRef) -> &str {
    let packages = ["java.lang.", "java.math.", "java.time.", "java.util."];
    let mut rest = packages
        .iter()
        .filter_map(|package| ty.name.strip_prefix(package));
    rest.next().unwrap_or(&ty.name)
}

fn unsupported<T>(feature: &str, span: Span) -> Result<T> {
    Err(Diagnostic::unsupported(feature, span))
}
