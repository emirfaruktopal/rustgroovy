//! `@Canonical` and `@Immutable`. As in Groovy's compiler, they add members to
//! their class before the rest of the code is checked. The members do what
//! Groovy's do, in the order that Groovy does it.

use rustgroovy_ast::{
    self as ast, Access, BinaryOp, ClassKind, Declaration, Expr, ExprKind, Function, Literal,
    Member, Modifiers, Param, Stmt, StmtKind, TypeRef, UnaryOp, Variable,
};
use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_runtime::{capitalized, decapitalized};

use crate::Result;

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
    let transforms = classes
        .iter()
        .map(|class| transform_of(class, imports))
        .collect::<Result<Vec<_>>>()?;
    let immutable: Vec<&str> = classes
        .iter()
        .zip(&transforms)
        .filter(|(class, found)| {
            class.kind == ClassKind::Enum || matches!(found, Some((Transform::Immutable, _)))
        })
        .map(|(class, _)| class.name.as_str())
        // A class of the script hides the one of a library.
        .chain(IMMUTABLE.iter().copied().filter(|name| {
            let mut own = classes.iter();
            !own.any(|class| class.name == *name)
        }))
        .collect();
    let mut expanded = Vec::new();
    for (class, found) in classes.iter().zip(transforms) {
        let Some((transform, span)) = found else {
            expanded.push(class.clone());
            continue;
        };
        if class.kind != ClassKind::Class {
            return unsupported("@Canonical and @Immutable on this kind of class", span);
        }
        if class.interfaces.iter().any(|ty| is_trait(&ty.name)) {
            return unsupported("@Canonical and @Immutable with traits", span);
        }
        let writer = Writer { class, span };
        expanded.push(match transform {
            Transform::Canonical => writer.canonical(classes)?,
            Transform::Immutable => writer.immutable(&immutable)?,
        });
    }
    Ok(expanded)
}

fn transform_of(class: &ast::Class, imports: &[&str]) -> Result<Option<(Transform, Span)>> {
    let mut found = None;
    for annotation in &class.annotations {
        let transform = match annotation.name.as_str() {
            "groovy.transform.Canonical" => Transform::Canonical,
            "groovy.transform.Immutable" => Transform::Immutable,
            name @ ("Canonical" | "Immutable") => {
                let imported = imports.iter().any(|import| {
                    *import == "groovy.transform.*"
                        || import.strip_prefix("groovy.transform.") == Some(name)
                });
                if !imported {
                    let message = format!("unable to resolve class {name} for annotation");
                    return Err(Diagnostic::invalid(message, annotation.span));
                }
                match name {
                    "Canonical" => Transform::Canonical,
                    _ => Transform::Immutable,
                }
            }
            _ => return unsupported("annotations", annotation.span),
        };
        if found.is_some() {
            return unsupported("several annotations on a class", annotation.span);
        }
        found = Some((transform, annotation.span));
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
    span: Span,
}

impl<'c> Writer<'c> {
    fn canonical(&self, classes: &[ast::Class]) -> Result<ast::Class> {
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
            let takes_map = |ty: Option<&TypeRef>| {
                ty.is_none_or(|ty| {
                    let name = ty.name.rsplit('.').next().unwrap_or(&ty.name);
                    matches!(name, "Object" | "Map" | "HashMap" | "AbstractMap")
                })
            };
            if let Some(first) = properties.first()
                && takes_map(first.ty)
            {
                let known = self.known_names(classes)?;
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
        class.members.extend(self.object_methods(&properties));
        Ok(class)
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
            if modifiers.visibility.is_some() {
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
            let value = self.expr(ExprKind::Ternary(
                Box::new(self.has_argument(property.name)),
                Box::new(self.immutable_copy(property, self.get_argument(property.name))),
                Box::new(self.zero(property.ty)),
            ));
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
        class.members.extend(self.object_methods(&properties));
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
            } if modifiers.visibility.is_none() && !modifiers.is_static => {
                Some((ty.as_ref(), variable))
            }
            _ => None,
        });
        fields
            .map(|(ty, variable)| {
                let prefix = match ty {
                    Some(ty) if ty.name == "boolean" => "is",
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
    fn object_methods(&self, properties: &[Property]) -> Vec<Member> {
        let mut methods = Vec::new();
        if !self.declares("toString", 0) {
            let mut text = self.string(&format!("{}(", self.class.name));
            for (number, property) in properties.iter().enumerate() {
                if number > 0 {
                    text = self.binary(BinaryOp::Add, text, self.string(", "));
                }
                text = self.binary(BinaryOp::Add, text, self.get(None, property));
            }
            text = self.binary(BinaryOp::Add, text, self.string(")"));
            methods.push(self.method("String", "toString", Vec::new(), vec![self.ret(text)]));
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
        methods
    }

    /// What `HashCodeHelper.updateHash` does with the value of a property.
    fn update_hash(&self, property: &Property) -> Stmt {
        let value = || self.name("value");
        let boolean = self.expr(ExprKind::Ternary(
            Box::new(value()),
            Box::new(self.int(79)),
            Box::new(self.int(97)),
        ));
        let is_boolean = self.expr(ExprKind::InstanceOf {
            value: Box::new(value()),
            ty: self.ty("Boolean"),
            negated: false,
        });
        let hash = self.call(Some(value()), "hashCode", Vec::new());
        let not_null = self.expr(ExprKind::Ternary(
            Box::new(is_boolean),
            Box::new(boolean),
            Box::new(hash),
        ));
        let part = self.expr(ExprKind::Ternary(
            Box::new(self.binary(BinaryOp::Equal, value(), self.null())),
            Box::new(self.int(0)),
            Box::new(not_null),
        ));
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
        let unknown = self.binary(
            BinaryOp::NotIn,
            self.name("key"),
            self.expr(ExprKind::List(known)),
        );
        let error = ExprKind::New {
            ty: self.ty("MissingPropertyException"),
            args: vec![self.name("key"), self.name(&self.class.name)],
            body: None,
        };
        let check = self.when(unknown, self.stmt(StmtKind::Throw(self.expr(error))));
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
