use rustgroovy_ast::{self as ast, BinaryOp, Literal, UnaryOp};
use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_runtime::{Class, Operator, Text, script_has_property};

use crate::hir::{self, Comparison, Expr, ExprKind, Variable};
use crate::{Resolver, Result};

impl Resolver<'_> {
    /// Checks for null where a conversion to a primitive type unboxes its value.
    pub(crate) fn converted(&self, value: Expr, to: Class) -> Expr {
        let name = match &value.kind {
            ExprKind::Read(Variable::Local(slot, _)) => self.scope.name(*slot),
            _ => None,
        };
        unboxed(value, to, name)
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
            E::Property { object, name, safe } => {
                if let Some(class) = self.qualified_class(expr) {
                    ExprKind::Class(class)
                } else if let Some(class) = self.qualified_class(object)
                    && name == "class"
                {
                    ExprKind::Class(class)
                } else {
                    ExprKind::Property {
                        object: self.boxed(object)?,
                        name: name.clone(),
                        safe: *safe,
                    }
                }
            }
            E::Index { object, index } => {
                let object = self.boxed(object)?;
                match &index.kind {
                    E::Range { .. } => ExprKind::Slice(object, Box::new(self.range(index)?)),
                    _ => {
                        let index = self.boxed(index)?;
                        check_argument(&index)?;
                        ExprKind::Index(object, index)
                    }
                }
            }
            E::Call {
                target,
                name,
                args,
                safe,
            } => self.call(target.as_deref(), name, args, *safe, span)?,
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
            } => ExprKind::Step {
                variable: self.target_variable(target)?,
                prefix: *prefix,
                increment: *increment,
            },
            E::Cast(ty, value) => {
                let class = Self::class(Some(ty))?;
                let value = self.expression(value)?;
                ExprKind::Cast(class, Box::new(self.converted(value, class)))
            }
            E::As(value, ty) => {
                let class = Self::class(Some(ty))?;
                let value = self.expression(value)?;
                ExprKind::As(class, Box::new(unboxed(value, class, None)))
            }
            E::InstanceOf { value, ty, negated } => {
                let class = Self::class(Some(ty))?;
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
            E::Range { .. } => return Err(Diagnostic::unsupported("ranges as values", span)),
        };
        Ok(Expr { kind, span })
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
            return Ok(ExprKind::Read(Variable::Local(local.slot, local.class)));
        }
        if let Some(class) = Class::find(name) {
            return Ok(ExprKind::Class(class));
        }
        self.check_global(name, span)?;
        Ok(ExprKind::Read(Variable::Global(self.global(name))))
    }

    /// Refuses names that mean something else than a variable in Groovy.
    fn check_global(&self, name: &str, span: Span) -> Result<()> {
        let is_package = matches!(name, "java" | "javax" | "groovy" | "org");
        if script_has_property(name) || name == "args" || is_package {
            return Err(Diagnostic::unsupported(format!("`{name}`"), span));
        }
        let is_accessor = |function: &ast::Function| {
            ["get", "set", "is"].iter().any(|prefix| {
                let property = function.name.strip_prefix(prefix);
                property.is_some_and(|property| property.eq_ignore_ascii_case(name))
            })
        };
        if self.functions.iter().any(is_accessor) {
            let feature = "methods that act as a property";
            return Err(Diagnostic::unsupported(feature, span));
        }
        // This may be a class that this implementation does not know.
        if name.starts_with(char::is_uppercase) && !self.globals.iter().any(|g| g == name) {
            return Err(Diagnostic::unsupported(format!("the class {name}"), span));
        }
        Ok(())
    }

    /// The class that a name such as `java.lang.Integer` stands for.
    fn qualified_class(&self, expr: &ast::Expr) -> Option<Class> {
        fn path(expr: &ast::Expr) -> Option<String> {
            match &expr.kind {
                ast::ExprKind::Name(name) => Some(name.clone()),
                ast::ExprKind::Property {
                    object,
                    name,
                    safe: false,
                } => Some(format!("{}.{name}", path(object)?)),
                _ => None,
            }
        }
        let path = path(expr)?;
        let first = path.split('.').next()?;
        if self.scope.find(first).is_some() {
            return None;
        }
        Class::find(&path)
    }

    fn call(
        &mut self,
        target: Option<&ast::Expr>,
        name: &str,
        args: &[ast::Expr],
        safe: bool,
        span: Span,
    ) -> Result<ExprKind> {
        let args = self.expressions(args)?;
        if let Some(target) = target {
            return Ok(ExprKind::CallMethod {
                object: self.boxed(target)?,
                name: name.to_owned(),
                args: check_arguments(args)?,
                safe,
            });
        }
        if let Some(local) = self.scope.find(name) {
            // `name(args)` calls the value of a local variable.
            let kind = ExprKind::Read(Variable::Local(local.slot, local.class));
            return Ok(ExprKind::CallMethod {
                object: Box::new(Expr { kind, span }),
                name: "call".into(),
                args,
                safe: false,
            });
        }
        let functions = (0..self.functions.len())
            .filter(|&index| self.functions[index].name == name)
            .collect();
        Ok(ExprKind::Call {
            name: name.to_owned(),
            functions,
            args,
        })
    }

    fn binary(&mut self, op: BinaryOp, left: &ast::Expr, right: &ast::Expr) -> Result<ExprKind> {
        let (left, right) = (self.boxed(left)?, self.boxed(right)?);
        if let Some(op) = operator(op) {
            let right = check_operand(op, &left, right)?;
            return Ok(ExprKind::Operate(op, left, right));
        }
        let op = match op {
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

        if let (
            None,
            E::Property {
                object,
                name,
                safe: false,
            },
        ) = (op, &target.kind)
        {
            return Ok(ExprKind::SetProperty {
                object: self.boxed(object)?,
                name: name.clone(),
                value: self.boxed(value)?,
            });
        }
        if let (None, E::Index { object, index }) = (op, &target.kind)
            && !matches!(index.kind, E::Range { .. })
        {
            return Ok(ExprKind::CallMethod {
                object: self.boxed(object)?,
                name: "putAt".into(),
                args: vec![self.expression(index)?, self.expression(value)?],
                safe: false,
            });
        }
        let value = self.boxed(value)?;
        let variable = self.target_variable(target)?;
        Ok(match op.and_then(operator) {
            Some(op) => ExprKind::Update(variable, op, value),
            None => {
                let value = match variable {
                    Variable::Local(_, class) => Box::new(self.converted(*value, class)),
                    Variable::Global(_) => value,
                };
                ExprKind::Assign(variable, value)
            }
        })
    }

    /// The variable that an assignment or `++` changes.
    fn target_variable(&mut self, target: &ast::Expr) -> Result<Variable> {
        let ast::ExprKind::Name(name) = &target.kind else {
            return Err(Diagnostic::unsupported(
                "changing a property or item in place",
                target.span,
            ));
        };
        if let Some(local) = self.scope.find(name) {
            if local.is_final {
                let message = format!("the final variable {name} cannot be changed");
                return Err(Diagnostic::invalid(message, target.span));
            }
            return Ok(Variable::Local(local.slot, local.class));
        }
        if Class::find(name).is_some() {
            let message = format!("{name} is a class, not a variable");
            return Err(Diagnostic::invalid(message, target.span));
        }
        self.check_global(name, target.span)?;
        Ok(Variable::Global(self.global(name)))
    }
}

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

fn check_arguments(args: Vec<Expr>) -> Result<Vec<Expr>> {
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
        name: None,
    };
    Ok(Box::new(Expr { kind, span }))
}

/// Marks a value whose class is known to fit a primitive type. Java's own
/// conversion does not accept null then.
pub(crate) fn unboxed(value: Expr, class: Class, name: Option<String>) -> Expr {
    let known = static_class(&value);
    let is_character = match value.kind {
        ExprKind::Read(Variable::Local(_, class)) | ExprKind::Cast(class, _) => {
            class == Class::Character
        }
        _ => false,
    };
    let known = known.or(is_character.then_some(Class::Character));
    if !class.is_primitive() || known != Some(class.boxed()) {
        return value;
    }
    let span = value.span;
    let value = Box::new(value);
    let kind = ExprKind::Unbox { class, value, name };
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
    match &expr.kind {
        ExprKind::Read(Variable::Local(_, class)) => width(*class).map(|_| *class),
        ExprKind::Unbox { value, .. } => static_class(value),
        _ => inner_class(expr),
    }
}

/// The same for a part of another expression. There Groovy takes variables of
/// primitive types for objects.
fn inner_class(expr: &Expr) -> Option<Class> {
    let class = match &expr.kind {
        ExprKind::Integer(_) => Class::PrimitiveInt,
        ExprKind::Long(_) => Class::PrimitiveLong,
        ExprKind::Float(_) => Class::PrimitiveFloat,
        ExprKind::Double(_) => Class::PrimitiveDouble,
        ExprKind::Cast(class, _) | ExprKind::As(class, _) => *class,
        ExprKind::Read(Variable::Local(_, class))
        | ExprKind::Step {
            variable: Variable::Local(_, class),
            ..
        } => class.boxed(),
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

/// The type of an expression if Groovy calculates with it as a primitive number.
fn primitive_class(expr: &Expr) -> Option<Class> {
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
