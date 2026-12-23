use rustgroovy_ast::{self as ast, Access, BinaryOp, Literal, UnaryOp};
use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_runtime::{Class, Operator, Text, script_has_property};

use crate::hir::{self, Comparison, Expr, ExprKind, Variable};
use crate::{Parent, Resolver, Result};

impl Resolver<'_> {
    /// Checks for null where a conversion to a primitive type unboxes its value.
    pub(crate) fn converted(&self, value: Expr, to: Class) -> Expr {
        let source = match &unrecorded(&value).kind {
            ExprKind::Read(Variable::Local(slot, _)) => {
                self.scope.name(*slot).map(|name| format!("\"{name}\""))
            }
            ExprKind::Read(Variable::Shared(..)) => {
                Some("the return value of \"groovy.lang.Reference.get()\"".into())
            }
            _ => None,
        };
        unboxed(value, to, source)
    }

    pub(crate) fn expressions(&mut self, list: &[ast::Expr]) -> Result<Vec<Expr>> {
        list.iter().map(|expr| self.expression(expr)).collect()
    }

    fn boxed(&mut self, expr: &ast::Expr) -> Result<Box<Expr>> {
        self.expression(expr).map(Box::new)
    }

    pub(crate) fn expression(&mut self, expr: &ast::Expr) -> Result<Expr> {
        use ast::ExprKind as E;

        let span = expr.span;
        let kind = match &expr.kind {
            E::Literal(literal) => self.literal(literal),
            E::GString { texts, values } => ExprKind::GString {
                texts: texts.iter().map(|text| Text::from(text.as_str())).collect(),
                values: self.expressions(values)?,
            },
            E::Name(name) => self.name(name, span)?,
            E::Property {
                object,
                name,
                access,
            } => {
                if let E::Super = object.kind {
                    self.check_super(span)?;
                    ExprKind::SuperProperty(name.clone())
                } else if let Some(field) = self.this_field(expr) {
                    ExprKind::Read(field.0)
                } else if let Some(class) = self.qualified_class(expr) {
                    ExprKind::Class(class)
                } else if let Some(class) = self.qualified_class(object)
                    && name == "class"
                {
                    ExprKind::Class(class)
                } else {
                    self.check_trait_static(object, span)?;
                    ExprKind::Property {
                        object: self.boxed(object)?,
                        name: name.clone(),
                        access: *access,
                    }
                }
            }
            E::Index {
                object,
                index,
                safe,
            } => {
                let object = self.boxed(object)?;
                let index = self.boxed(index)?;
                check_argument(&index)?;
                ExprKind::Index {
                    object,
                    index,
                    safe: *safe,
                }
            }
            E::Computed {
                target,
                name,
                args,
                access,
            } => {
                let object = target.as_deref().map(|target| self.computed_object(target));
                let object = object.transpose()?;
                let name = self.expression(name)?;
                let args = args.as_deref().map(|args| self.expressions(args));
                let args = args.transpose()?.map(check_arguments).transpose()?;
                ExprKind::Computed(Box::new(hir::Computed {
                    object,
                    name,
                    args,
                    access: *access,
                }))
            }
            E::CallValue { callee, args } => {
                let callee = self.boxed(callee)?;
                let args = check_arguments(self.expressions(args)?)?;
                self.call_object(callee, args, Access::Plain, span)?
            }
            E::MethodPointer(object, name) => {
                ExprKind::MethodPointer(self.boxed(object)?, name.clone())
            }
            E::List(items) => ExprKind::List(self.expressions(items)?),
            E::Map(entries) => {
                let mut resolved = Vec::new();
                for entry in entries {
                    resolved.push(match entry {
                        ast::MapEntry::Pair(key, value) => {
                            (Some(self.expression(key)?), self.expression(value)?)
                        }
                        ast::MapEntry::Spread(map) => (None, self.expression(map)?),
                    });
                }
                ExprKind::Map(resolved)
            }
            E::Spread(value) => ExprKind::Spread(self.boxed(value)?),
            E::Closure(closure) => ExprKind::Closure(self.closure(closure)?),
            E::ImmutableCopy(value) => ExprKind::ImmutableCopy(self.boxed(value)?),
            E::This => ExprKind::This,
            E::Super => return Err(Diagnostic::unsupported("`super` without a member", span)),
            E::OuterThis(ty) => self.outer_this(ty)?,
            E::Attribute {
                object,
                name,
                access,
            } => ExprKind::Attribute {
                object: self.boxed(object)?,
                name: name.clone(),
                access: *access,
            },
            E::New { ty, args, body } => self.creation(ty, args, body.as_deref(), span)?,
            E::CallConstructor { .. } => {
                let message =
                    "another constructor can only be called at the start of a constructor";
                return Err(Diagnostic::invalid(message, span));
            }
            E::Call {
                target,
                name,
                args,
                access,
            } => self.call(target.as_deref(), name, args, *access, span)?,
            E::Unary(UnaryOp::Plus, value)
                if matches!(value.kind, E::Literal(Literal::Null | Literal::Boolean(_))) =>
            {
                return Err(Diagnostic::unsupported("`+` on this value", span));
            }
            E::Unary(op, value) => {
                let value = self.boxed(value)?;
                match op {
                    UnaryOp::Not => ExprKind::Not(value),
                    UnaryOp::Minus => ExprKind::Negate(value),
                    UnaryOp::Plus => ExprKind::PlusSign(value),
                    UnaryOp::BitNot => ExprKind::BitNot(value),
                }
            }
            E::Binary(op, left, right) => self.binary(*op, left, right)?,
            E::And(left, right) => ExprKind::And(self.boxed(left)?, self.boxed(right)?),
            E::Or(left, right) => ExprKind::Or(self.boxed(left)?, self.boxed(right)?),
            E::Ternary(condition, then, otherwise) => {
                let condition = self.boxed(condition)?;
                let (then, otherwise) = unify(self.boxed(then)?, self.boxed(otherwise)?);
                ExprKind::Ternary(condition, then, otherwise)
            }
            E::Elvis(value, otherwise) => {
                let (value, otherwise) = unify(self.boxed(value)?, self.boxed(otherwise)?);
                ExprKind::Elvis(value, otherwise)
            }
            E::Assign { op, target, value } => self.assign(*op, target, value)?,
            E::Step {
                prefix,
                increment,
                target,
            } => match self.check_step(target, *prefix)? {
                Target::Place(place) => ExprKind::StepPlace {
                    place: Box::new(place),
                    prefix: *prefix,
                    increment: *increment,
                },
                Target::Variable(variable) => ExprKind::Step {
                    variable,
                    prefix: *prefix,
                    increment: *increment,
                },
            },
            E::Cast(ty, value) => {
                let class = self.class(Some(ty))?;
                let value = self.expression(value)?;
                ExprKind::Cast(class, Box::new(self.converted(value, class)))
            }
            E::As(value, ty) => {
                let class = self.class(Some(ty))?;
                if self.is_trait(class) {
                    return Err(Diagnostic::unsupported("`as` with a trait", ty.span));
                }
                let value = self.expression(value)?;
                ExprKind::As(class, Box::new(unboxed(value, class, None)))
            }
            E::InstanceOf { value, ty, negated } => {
                let class = self.class(Some(ty))?;
                if class.is_primitive() {
                    let message = "`instanceof` does not work with primitive types";
                    return Err(Diagnostic::invalid(message, ty.span));
                }
                let test = ExprKind::InstanceOf(class, self.boxed(value)?);
                if *negated {
                    ExprKind::Not(Box::new(Expr { kind: test, span }))
                } else {
                    test
                }
            }
            E::Range { .. } => ExprKind::Range(Box::new(self.range(expr)?)),
        };
        Ok(self.record(expr, Expr { kind, span }))
    }

    fn literal(&mut self, literal: &Literal) -> ExprKind {
        match literal {
            Literal::Null => ExprKind::Null,
            Literal::Boolean(value) => ExprKind::Boolean(*value),
            Literal::Integer(value) => ExprKind::Integer(*value),
            Literal::Long(value) => ExprKind::Long(*value),
            Literal::Float(value) => ExprKind::Float(*value),
            Literal::Double(value) => ExprKind::Double(*value),
            Literal::String(_) | Literal::BigInteger(_) | Literal::BigDecimal(_) => {
                let known = self.constants.iter().position(|known| known == literal);
                ExprKind::Constant(known.unwrap_or_else(|| {
                    self.constants.push(literal.clone());
                    self.constants.len() - 1
                }))
            }
        }
    }

    pub(crate) fn range(&mut self, expr: &ast::Expr) -> Result<hir::Range> {
        let ast::ExprKind::Range {
            from,
            to,
            exclude_from,
            exclude_to,
        } = &expr.kind
        else {
            unreachable!("only called for ranges")
        };
        Ok(hir::Range {
            from: self.expression(from)?,
            to: self.expression(to)?,
            exclude_from: *exclude_from,
            exclude_to: *exclude_to,
        })
    }

    fn name(&mut self, name: &str, span: Span) -> Result<ExprKind> {
        if let Some(local) = self.scope.find(name) {
            return Ok(ExprKind::Read(local.variable));
        }
        if matches!(self.current, Parent::Closure(_)) && CLOSURE_PROPERTIES.contains(&name) {
            return Ok(ExprKind::Property {
                object: Box::new(Expr {
                    kind: ExprKind::ThisClosure,
                    span,
                }),
                name: name.to_owned(),
                access: Access::Plain,
            });
        }
        let in_closure = matches!(self.current, Parent::Closure(_));
        if let Some(class) = self.context.class
            && !in_closure
            && let Some((field, _)) = self.own_field(class, name)
            && !(self.context.is_static && matches!(field, Variable::Field(..)))
        {
            return Ok(ExprKind::Read(field));
        }
        if let Some(class) = self.find_class(name) {
            return Ok(ExprKind::Class(class));
        }
        if let Some(object) = self.implicit_object(name, span)? {
            return Ok(ExprKind::Property {
                object: Box::new(object),
                name: name.to_owned(),
                access: Access::Plain,
            });
        }
        self.check_global(name, span)?;
        Ok(ExprKind::Read(Variable::Global(self.global(name))))
    }

    /// The object whose property a name stands for in the code of a class.
    fn implicit_object(&self, name: &str, span: Span) -> Result<Option<Expr>> {
        if self.context.class.is_none() || matches!(self.current, Parent::Closure(_)) {
            return Ok(None);
        }
        if self.context.is_static && !self.has_static(name) {
            let message = format!("there is no variable or static field {name} here");
            return Err(Diagnostic::invalid(message, span));
        }
        let kind = ExprKind::This;
        Ok(Some(Expr { kind, span }))
    }

    /// The field behind `this.name`, and whether it is final.
    fn this_field(&self, expr: &ast::Expr) -> Option<(Variable, bool)> {
        let (ast::ExprKind::Property { object, name, .. }
        | ast::ExprKind::Attribute { object, name, .. }) = &expr.kind
        else {
            return None;
        };
        if object.kind != ast::ExprKind::This || matches!(self.current, Parent::Closure(_)) {
            return None;
        }
        let field = self.own_field(self.context.class?, name)?;
        let fits = !self.context.is_static || matches!(field.0, Variable::Static(..));
        fits.then_some(field)
    }

    /// Refuses names that mean something else than a variable in Groovy.
    fn check_global(&self, name: &str, span: Span) -> Result<()> {
        if self.context.class.is_some() {
            return Ok(());
        }
        let is_package = matches!(name, "java" | "javax" | "groovy" | "org");
        if name == self.script_class {
            return Err(Diagnostic::unsupported("the class of the script", span));
        }
        if script_has_property(name) || name == "args" || is_package {
            return Err(Diagnostic::unsupported(format!("`{name}`"), span));
        }
        let is_accessor = |function: &String| {
            ["get", "set", "is"].iter().any(|prefix| {
                let property = function.strip_prefix(prefix);
                property.is_some_and(|property| property.eq_ignore_ascii_case(name))
            })
        };
        if self.names.iter().any(is_accessor) {
            let feature = "methods that act as a property";
            return Err(Diagnostic::unsupported(feature, span));
        }
        // This may be a class that this implementation does not know.
        if name.starts_with(char::is_uppercase) && !self.globals.iter().any(|g| g == name) {
            return Err(Diagnostic::unsupported(format!("the class {name}"), span));
        }
        Ok(())
    }

    /// In a trait, `super` means the trait before it, which classes do not
    /// keep.
    fn check_super(&self, span: Span) -> Result<()> {
        match self.context.trait_method {
            Some(_) => Err(Diagnostic::unsupported("`super` in a trait", span)),
            None => Ok(()),
        }
    }

    /// Groovy's compiler rejects `++` and `--` on the fields of a trait in
    /// its methods.
    fn check_step(&mut self, target: &ast::Expr, prefix: bool) -> Result<Target> {
        let fields = self
            .context
            .trait_method
            .and_then(|span| self.trait_fields.get(&span));
        let name = match &target.kind {
            ast::ExprKind::Name(name) if self.scope.find(name).is_none() => Some(name),
            ast::ExprKind::Property { object, name, .. } if object.kind == ast::ExprKind::This => {
                Some(name)
            }
            _ => None,
        };
        if let (Some(fields), Some(name)) = (fields, name)
            && fields.contains(name)
        {
            let place = if prefix { "Prefix" } else { "Postfix" };
            let message = format!(
                "{place} expressions on trait fields/properties are not supported in traits."
            );
            return Err(Diagnostic::invalid(message, target.span));
        }
        self.target(target)
    }

    /// Groovy keeps the static members of a trait in each class that
    /// implements it, and fails in its own way on the trait itself.
    fn check_trait_static(&self, object: &ast::Expr, span: Span) -> Result<()> {
        match self.qualified_class(object) {
            Some(class) if self.is_trait(class) => Err(Diagnostic::unsupported(
                "static members through the trait itself",
                span,
            )),
            _ => Ok(()),
        }
    }

    /// The class that a name such as `java.lang.Integer` stands for.
    pub(crate) fn qualified_class(&self, expr: &ast::Expr) -> Option<Class> {
        fn path(expr: &ast::Expr) -> Option<String> {
            match &expr.kind {
                ast::ExprKind::Name(name) => Some(name.clone()),
                ast::ExprKind::Property {
                    object,
                    name,
                    access: Access::Plain,
                } => Some(format!("{}.{name}", path(object)?)),
                _ => None,
            }
        }
        let path = path(expr)?;
        let first = path.split('.').next()?;
        if self.scope.find(first).is_some() {
            return None;
        }
        self.find_class(&path)
    }

    fn call(
        &mut self,
        target: Option<&ast::Expr>,
        name: &str,
        args: &[ast::Expr],
        access: Access,
        span: Span,
    ) -> Result<ExprKind> {
        if let Some(target) = target
            && target.kind == ast::ExprKind::Super
        {
            self.check_super(span)?;
            let args = check_arguments(self.expressions(args)?)?;
            return Ok(ExprKind::CallSuper(name.to_owned(), args));
        }
        if let Some(target) = target {
            self.check_trait_static(target, span)?;
            // The target comes first, so that closures get their numbers in
            // the order of the source.
            let object = self.boxed(target)?;
            let args = check_arguments(self.expressions(args)?)?;
            // Groovy does not look at the types of properties.
            let is_property = matches!(
                target.kind,
                ast::ExprKind::Property { .. } | ast::ExprKind::Attribute { .. }
            );
            if name == "call" && access != Access::Spread && !is_property {
                return self.call_object(object, args, access, span);
            }
            return Ok(ExprKind::CallMethod {
                object,
                name: name.to_owned(),
                args,
                access,
            });
        }
        let local = self.scope.find(name).map(|local| local.variable);
        let args = self.expressions(args)?;
        if let Some(variable) = local {
            // `name(args)` calls the value of a local variable.
            let kind = ExprKind::Read(variable);
            return self.call_object(Box::new(Expr { kind, span }), args, Access::Plain, span);
        }
        if matches!(self.current, Parent::Closure(_)) && is_closure_method(name) {
            let kind = ExprKind::ThisClosure;
            return Ok(ExprKind::CallMethod {
                object: Box::new(Expr { kind, span }),
                name: name.to_owned(),
                args,
                access: Access::Plain,
            });
        }
        if self.context.class.is_some() {
            let functions = Vec::new();
            let name = name.to_owned();
            return Ok(ExprKind::Call {
                name,
                functions,
                args,
            });
        }
        let functions = (0..self.names.len())
            .filter(|&index| self.names[index] == name)
            .collect();
        Ok(ExprKind::Call {
            name: name.to_owned(),
            functions,
            args,
        })
    }

    /// `object.call(args)`
    fn call_object(
        &self,
        object: Box<Expr>,
        args: Vec<Expr>,
        access: Access,
        span: Span,
    ) -> Result<ExprKind> {
        let Some((name, params)) = self.functional_call(&object) else {
            return Ok(ExprKind::CallMethod {
                object,
                name: "call".into(),
                args,
                access,
            });
        };
        let is_spread = |arg: &Expr| matches!(arg.kind, ExprKind::Spread(_));
        if args.len() != params.len() || args.iter().any(is_spread) {
            // The code that Groovy generates for this is not valid.
            return Err(Diagnostic::unsupported(
                "calling an object of an interface with other arguments than its method has",
                span,
            ));
        }
        Ok(ExprKind::CallFunctional(Box::new(hir::FunctionalCall {
            object: *object,
            name,
            params,
            args,
        })))
    }

    fn binary(&mut self, op: BinaryOp, left: &ast::Expr, right: &ast::Expr) -> Result<ExprKind> {
        let (left, right) = (self.boxed(left)?, self.boxed(right)?);
        if let Some(op) = operator(op) {
            let right = check_operand(op, &left, right)?;
            return Ok(ExprKind::Operate(op, left, right));
        }
        let op = match op {
            BinaryOp::Find => return Ok(ExprKind::Find(left, right)),
            BinaryOp::Match => return Ok(ExprKind::Match(left, right)),
            BinaryOp::In => return Ok(ExprKind::In(left, right)),
            BinaryOp::NotIn => {
                let span = left.span.to(right.span);
                let kind = ExprKind::In(left, right);
                return Ok(ExprKind::Not(Box::new(Expr { kind, span })));
            }
            BinaryOp::NotEqual => Comparison::NotEqual,
            BinaryOp::Less => Comparison::Less,
            BinaryOp::LessEqual => Comparison::LessEqual,
            BinaryOp::Greater => Comparison::Greater,
            BinaryOp::GreaterEqual => Comparison::GreaterEqual,
            BinaryOp::Compare => Comparison::Order,
            _ => Comparison::Equal,
        };
        let is_fraction = |class| matches!(class, Class::PrimitiveFloat | Class::PrimitiveDouble);
        let primitive = match (primitive_class(&left), primitive_class(&right)) {
            (Some(a), Some(b)) => is_fraction(a) || is_fraction(b),
            _ => false,
        };
        Ok(ExprKind::Compare {
            op,
            left,
            right,
            primitive,
        })
    }

    fn assign(
        &mut self,
        op: Option<BinaryOp>,
        target: &ast::Expr,
        value: &ast::Expr,
    ) -> Result<ExprKind> {
        use ast::ExprKind as E;

        if let Some(op) = op.and_then(operator) {
            let target = self.target(target)?;
            let value = self.boxed(value)?;
            return Ok(match target {
                Target::Place(place) => ExprKind::UpdatePlace(Box::new(place), op, value),
                Target::Variable(variable) => ExprKind::Update(variable, op, value),
            });
        }
        if let E::Computed {
            target: Some(object),
            name,
            args: None,
            access: access @ (Access::Plain | Access::Safe),
        } = &target.kind
        {
            return Ok(ExprKind::SetComputed {
                object: Box::new(self.computed_object(object)?),
                name: self.boxed(name)?,
                value: self.boxed(value)?,
                safe: *access == Access::Safe,
            });
        }
        if let Some(field) = self.this_field(target) {
            self.check_final(field, target.span)?;
            let value = self.boxed(value)?;
            return Ok(ExprKind::Assign(field.0, value));
        }
        if let E::Attribute {
            object,
            name,
            access: Access::Plain,
        } = &target.kind
        {
            return Ok(ExprKind::SetAttribute {
                object: self.boxed(object)?,
                name: name.clone(),
                value: self.boxed(value)?,
            });
        } else if let E::Property {
            object,
            name,
            access: access @ (Access::Plain | Access::Safe),
        } = &target.kind
        {
            self.check_trait_static(object, target.span)?;
            return Ok(ExprKind::SetProperty {
                object: self.boxed(object)?,
                name: name.clone(),
                value: self.boxed(value)?,
                safe: *access == Access::Safe,
            });
        } else if let E::Index {
            object,
            index,
            safe,
        } = &target.kind
        {
            return Ok(ExprKind::SetIndex {
                object: self.boxed(object)?,
                index: self.boxed(index)?,
                value: self.boxed(value)?,
                safe: *safe,
            });
        } else if let E::Name(name) = &target.kind
            && matches!(self.current, Parent::Closure(_))
            && CLOSURE_PROPERTIES.contains(&name.as_str())
            && self.scope.find(name).is_none()
        {
            let kind = ExprKind::ThisClosure;
            let span = target.span;
            return Ok(ExprKind::SetProperty {
                object: Box::new(Expr { kind, span }),
                name: name.clone(),
                value: self.boxed(value)?,
                safe: false,
            });
        }
        self.use_target(target);
        let value = self.boxed(value)?;
        let Some(variable) = self.target_variable(target)? else {
            let (kind, span) = (ExprKind::This, target.span);
            let E::Name(name) = &target.kind else {
                unreachable!("only names have an implicit object")
            };
            return Ok(ExprKind::SetProperty {
                object: Box::new(Expr { kind, span }),
                name: name.clone(),
                value,
                safe: false,
            });
        };
        let value = match variable.class() {
            Some(class) => Box::new(self.converted(*value, class)),
            None => value,
        };
        Ok(ExprKind::Assign(variable, value))
    }

    /// What an operator such as `+=` or `++` changes.
    fn target(&mut self, target: &ast::Expr) -> Result<Target> {
        if let Some(field) = self.this_field(target) {
            self.check_final(field, target.span)?;
            return Ok(Target::Variable(field.0));
        }
        if let Some(place) = self.place(target)? {
            return Ok(Target::Place(place));
        }
        Ok(match self.target_variable(target)? {
            Some(variable) => Target::Variable(variable),
            None => {
                let (kind, span) = (ExprKind::This, target.span);
                let ast::ExprKind::Name(name) = &target.kind else {
                    unreachable!("only names have an implicit object")
                };
                Target::Place(hir::Place::Property(Expr { kind, span }, name.clone()))
            }
        })
    }

    fn computed_object(&mut self, target: &ast::Expr) -> Result<Expr> {
        if target.kind == ast::ExprKind::Super {
            let feature = "computed member names after `super`";
            return Err(Diagnostic::unsupported(feature, target.span));
        }
        self.check_trait_static(target, target.span)?;
        self.expression(target)
    }

    fn check_final(&self, (field, is_final): (Variable, bool), span: Span) -> Result<()> {
        if is_final
            && !(self.context.initializes
                && self.context.is_static == matches!(field, Variable::Static(..)))
        {
            let message = "this final field can only be set when the object is created";
            return Err(Diagnostic::invalid(message, span));
        }
        Ok(())
    }

    /// The property or item that an assignment or `++` changes, or `None` for
    /// a variable.
    fn place(&mut self, target: &ast::Expr) -> Result<Option<hir::Place>> {
        use ast::ExprKind as E;

        Ok(match &target.kind {
            E::Property {
                object,
                name,
                access: Access::Plain,
            } if object.kind != E::Super => {
                self.check_trait_static(object, target.span)?;
                Some(hir::Place::Property(self.expression(object)?, name.clone()))
            }
            E::Computed {
                target: Some(object),
                name,
                args: None,
                access: Access::Plain,
            } => Some(hir::Place::Computed(
                self.computed_object(object)?,
                self.expression(name)?,
            )),
            E::Index {
                object,
                index,
                safe: false,
            } => Some(hir::Place::Index(
                self.expression(object)?,
                self.expression(index)?,
            )),
            _ => None,
        })
    }

    /// Notes the variable that an assignment changes, because Groovy looks at
    /// it before the value.
    pub(crate) fn use_target(&self, target: &ast::Expr) {
        if let ast::ExprKind::Name(name) = &target.kind {
            self.scope.find(name);
        }
    }

    /// The variable that an assignment or `++` changes, or `None` for a
    /// property of `this`.
    pub(crate) fn target_variable(&mut self, target: &ast::Expr) -> Result<Option<Variable>> {
        let ast::ExprKind::Name(name) = &target.kind else {
            return Err(Diagnostic::unsupported(
                "changing this in place",
                target.span,
            ));
        };
        if let Some(local) = self.scope.find(name) {
            if local.is_final {
                let message = format!("the final variable {name} cannot be changed");
                return Err(Diagnostic::invalid(message, target.span));
            }
            return Ok(Some(local.variable));
        }
        let in_closure = matches!(self.current, Parent::Closure(_));
        if let Some(class) = self.context.class
            && let Some(field) = self.own_field(class, name)
        {
            if in_closure && field.1 {
                let message = format!("the final field {name} cannot be changed in a closure");
                return Err(Diagnostic::invalid(message, target.span));
            }
            if !in_closure && !(self.context.is_static && matches!(field.0, Variable::Field(..))) {
                self.check_final(field, target.span)?;
                return Ok(Some(field.0));
            }
        } else if self.find_class(name).is_some() {
            let message = format!("{name} is a class, not a variable");
            return Err(Diagnostic::invalid(message, target.span));
        }
        if self.implicit_object(name, target.span)?.is_some() {
            return Ok(None);
        }
        if self.context.class.is_none() && *name == self.script_class {
            let message = format!(
                "you tried to assign a value to the class '{name}'. Do you have a script with this name?"
            );
            return Err(Diagnostic::invalid(message, target.span));
        }
        self.check_global(name, target.span)?;
        Ok(Some(Variable::Global(self.global(name))))
    }
}

/// What an operator changes.
enum Target {
    Variable(Variable),
    Place(hir::Place),
}

/// The properties of a closure that its code finds before all others.
const CLOSURE_PROPERTIES: &[&str] = &[
    "class",
    "delegate",
    "directive",
    "maximumNumberOfParameters",
    "metaClass",
    "owner",
    "parameterTypes",
    "resolveStrategy",
    "thisObject",
];

/// The methods of a closure that its code finds before all others.
/// Whether closures have a method of this name, which calls without an object
/// in them find first.
pub fn is_closure_method(name: &str) -> bool {
    CLOSURE_METHODS.contains(&name)
}

const CLOSURE_METHODS: &[&str] = &[
    "andThen",
    "andThenSelf",
    "asWritable",
    "call",
    "clone",
    "compose",
    "composeSelf",
    "curry",
    "dehydrate",
    "doCall",
    "getDelegate",
    "getDirective",
    "getMaximumNumberOfParameters",
    "getMetaClass",
    "getOwner",
    "getParameterTypes",
    "getProperty",
    "getResolveStrategy",
    "getThisObject",
    "invokeMethod",
    "isCase",
    "leftShift",
    "memoize",
    "memoizeAtLeast",
    "memoizeAtMost",
    "memoizeBetween",
    "ncurry",
    "rcurry",
    "rehydrate",
    "rightShift",
    "run",
    "setDelegate",
    "setDirective",
    "setMetaClass",
    "setProperty",
    "setResolveStrategy",
    "trampoline",
];

fn operator(op: BinaryOp) -> Option<Operator> {
    Some(match op {
        BinaryOp::Add => Operator::Add,
        BinaryOp::Subtract => Operator::Subtract,
        BinaryOp::Multiply => Operator::Multiply,
        BinaryOp::Divide => Operator::Divide,
        BinaryOp::Remainder => Operator::Remainder,
        BinaryOp::Power => Operator::Power,
        BinaryOp::ShiftLeft => Operator::ShiftLeft,
        BinaryOp::ShiftRight => Operator::ShiftRight,
        BinaryOp::ShiftRightUnsigned => Operator::ShiftRightUnsigned,
        BinaryOp::BitAnd => Operator::BitAnd,
        BinaryOp::BitOr => Operator::BitOr,
        BinaryOp::BitXor => Operator::BitXor,
        _ => return None,
    })
}

/// The class of an operand that is written as a cast.
fn cast_class(expr: &Expr) -> Option<Class> {
    match expr.kind {
        ExprKind::Cast(class, _) | ExprKind::As(class, _) => Some(class),
        _ => None,
    }
}

/// Refuses casts that only change which method Groovy looks for.
fn check_argument(arg: &Expr) -> Result<()> {
    match cast_class(arg) {
        Some(class) if class.is_abstract() => {
            let feature = format!("an argument with a cast to {}", class.name());
            Err(Diagnostic::unsupported(feature, arg.span))
        }
        _ => Ok(()),
    }
}

pub(crate) fn check_arguments(args: Vec<Expr>) -> Result<Vec<Expr>> {
    args.iter().try_for_each(check_argument)?;
    Ok(args)
}

/// The same for the right side of an operator.
fn check_operand(op: Operator, left: &Expr, right: Box<Expr>) -> Result<Box<Expr>> {
    let Some(class) = cast_class(&right) else {
        return Ok(right);
    };
    let is_text = matches!(left.kind, ExprKind::GString { .. });
    let is_simple = matches!(
        op,
        Operator::Add | Operator::Subtract | Operator::Multiply | Operator::Divide
    );
    if class.is_abstract()
        && !(is_text && op == Operator::Add)
        && !(class == Class::Number && is_simple)
    {
        let feature = format!("an operand with a cast to {}", class.name());
        return Err(Diagnostic::unsupported(feature, right.span));
    }
    if !class.is_number() || class == Class::Number {
        return Ok(right);
    }
    // Null fails in another way than without the cast.
    let span = right.span;
    let kind = ExprKind::Unbox {
        class,
        value: right,
        source: None,
    };
    Ok(Box::new(Expr { kind, span }))
}

/// Marks a value whose class is known to fit a primitive type. Java's own
/// conversion does not accept null then.
pub(crate) fn unboxed(value: Expr, class: Class, source: Option<String>) -> Expr {
    let known = static_class(&value);
    let is_character = match unrecorded(&value).kind {
        ExprKind::Read(variable) => variable.class() == Some(Class::Character),
        ExprKind::Cast(class, _) => class == Class::Character,
        _ => false,
    };
    let known = known.or(is_character.then_some(Class::Character));
    if !class.is_primitive() || known != Some(class.boxed()) {
        return value;
    }
    let span = value.span;
    let value = Box::new(value);
    let kind = ExprKind::Unbox {
        class,
        value,
        source,
    };
    Expr { kind, span }
}

/// Converts both results of a conditional expression to the wider type if their
/// types are numbers and at least one is primitive.
fn unify(then: Box<Expr>, otherwise: Box<Expr>) -> (Box<Expr>, Box<Expr>) {
    let (Some(a), Some(b)) = (static_class(&then), static_class(&otherwise)) else {
        return (then, otherwise);
    };
    let Some(class) = common_class(a, b) else {
        return (then, otherwise);
    };
    let widen = |from: Class, expr: Box<Expr>| {
        if from.boxed() == class.boxed() {
            return expr;
        }
        let span = expr.span;
        let kind = ExprKind::Widen(class, expr);
        Box::new(Expr { kind, span })
    };
    (widen(a, then), widen(b, otherwise))
}

/// The type that both number types are converted to, if any.
fn common_class(a: Class, b: Class) -> Option<Class> {
    if a == b {
        return Some(a);
    }
    let class = if width(a) > width(b) { a } else { b };
    match (a.is_primitive(), b.is_primitive()) {
        (true, true) => Some(class),
        (false, false) => None,
        _ => Some(class.boxed()),
    }
}

/// The place of a number type in the order of widening conversions.
fn width(class: Class) -> Option<usize> {
    [
        Class::Byte,
        Class::Short,
        Class::Integer,
        Class::Long,
        Class::Float,
        Class::Double,
    ]
    .iter()
    .position(|known| *known == class.boxed())
}

/// The number type that Groovy's compiler knows for an expression: a primitive
/// type or its class. It does not know the type of most operators and calls.
fn static_class(expr: &Expr) -> Option<Class> {
    match &unrecorded(expr).kind {
        ExprKind::Read(variable) => variable.class().filter(|class| width(*class).is_some()),
        ExprKind::Unbox { value, .. } => static_class(value),
        _ => inner_class(expr),
    }
}

/// The same for a part of another expression. There Groovy takes variables of
/// primitive types for objects.
fn inner_class(expr: &Expr) -> Option<Class> {
    let class = match &unrecorded(expr).kind {
        ExprKind::Integer(_) => Class::PrimitiveInt,
        ExprKind::Long(_) => Class::PrimitiveLong,
        ExprKind::Float(_) => Class::PrimitiveFloat,
        ExprKind::Double(_) => Class::PrimitiveDouble,
        ExprKind::Cast(class, _) | ExprKind::As(class, _) => *class,
        ExprKind::Read(variable) | ExprKind::Step { variable, .. } => variable.class()?.boxed(),
        ExprKind::Widen(_, value)
        | ExprKind::Unbox { value, .. }
        | ExprKind::Negate(value)
        | ExprKind::PlusSign(value)
        | ExprKind::BitNot(value) => return inner_class(value),
        ExprKind::Ternary(_, then, otherwise) | ExprKind::Elvis(then, otherwise) => {
            return common_class(inner_class(then)?, inner_class(otherwise)?);
        }
        _ => return None,
    };
    width(class).map(|_| class)
}

/// The expression whose value an assertion records.
pub(crate) fn unrecorded(expr: &Expr) -> &Expr {
    match &expr.kind {
        ExprKind::Record(_, value) => value,
        _ => expr,
    }
}

/// The type of an expression if Groovy calculates with it as a primitive number.
fn primitive_class(expr: &Expr) -> Option<Class> {
    let expr = unrecorded(expr);
    match &expr.kind {
        ExprKind::Integer(_)
        | ExprKind::Long(_)
        | ExprKind::Float(_)
        | ExprKind::Double(_)
        | ExprKind::Read(_)
        | ExprKind::Cast(..)
        | ExprKind::As(..) => static_class(expr).filter(|class| class.is_primitive()),
        ExprKind::Unbox { value, .. } => primitive_class(value),
        ExprKind::Negate(value)
            if matches!(
                value.kind,
                ExprKind::Integer(_) | ExprKind::Long(_) | ExprKind::Float(_) | ExprKind::Double(_)
            ) =>
        {
            static_class(value)
        }
        ExprKind::Operate(
            op @ (Operator::Add | Operator::Subtract | Operator::Multiply | Operator::Divide),
            left,
            right,
        ) => {
            let classes = [primitive_class(left)?, primitive_class(right)?];
            let fraction = [Class::PrimitiveFloat, Class::PrimitiveDouble];
            if classes.iter().any(|class| fraction.contains(class)) {
                Some(Class::PrimitiveDouble)
            } else if *op == Operator::Divide {
                // Dividing whole numbers gives a BigDecimal.
                None
            } else {
                Some(Class::PrimitiveLong)
            }
        }
        _ => None,
    }
}
