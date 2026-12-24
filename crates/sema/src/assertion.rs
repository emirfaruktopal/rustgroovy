//! What the message of a failed assertion shows.

use rustgroovy_ast::{self as ast, Access, BinaryOp, ExprKind as E, Literal, MapEntry, UnaryOp};
use rustgroovy_runtime::{Class, double_to_string, float_to_string};

use crate::hir::{self, Expr, ExprKind};
use crate::{Parent, Resolver};

/// An assertion whose condition is being resolved.
pub(crate) struct Assertion {
    /// The code that contains the assertion. Closures in it show no values.
    code: Parent,
    source: String,
    /// Where `source` starts in the script.
    start: u32,
    /// The lines of the source without the whitespace around them, joined by
    /// spaces, as Groovy shows them.
    text: String,
    /// Where each line of `text` starts in `source`, and in which column.
    lines: Vec<(usize, usize)>,
    /// A feature that the message would need.
    missing: Option<&'static str>,
}

impl Assertion {
    pub(crate) fn new(source: &str, start: u32, code: Parent) -> Self {
        let mut text = String::new();
        let mut lines = Vec::new();
        let mut line_start = 0;
        for line in source.split('\n') {
            let kept = line.trim();
            if !kept.is_empty() {
                if !text.is_empty() {
                    text.push(' ');
                }
                let indent = line.len() - line.trim_start().len();
                lines.push((line_start + indent, text.encode_utf16().count()));
                text.push_str(kept);
            }
            line_start += line.len() + 1;
        }
        Self {
            code,
            source: source.to_owned(),
            start,
            text,
            lines,
            missing: None,
        }
    }

    /// The text of the message, or the feature that it needs.
    pub(crate) fn finish(self) -> Result<String, &'static str> {
        match self.missing {
            Some(feature) => Err(feature),
            None => Ok(self.text),
        }
    }

    /// The column in the text, counted from 1, of a place in the script.
    fn column(&self, offset: usize) -> usize {
        let &(line_start, column) = self
            .lines
            .iter()
            .rev()
            .find(|(line_start, _)| *line_start <= offset)
            .unwrap_or(&(0, 0));
        column + self.source[line_start..offset].encode_utf16().count() + 1
    }

    /// Where a place in the script is in `source`.
    fn offset(&self, position: u32) -> usize {
        (position - self.start) as usize
    }

    /// Where the next token at or after `from` starts that is no closing
    /// parenthesis.
    fn next_token(&self, from: usize) -> usize {
        let mut rest = &self.source[from..];
        loop {
            rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ')');
            rest = if let Some(comment) = rest.strip_prefix("//") {
                comment.find('\n').map_or("", |end| &comment[end..])
            } else if let Some(comment) = rest.strip_prefix("/*") {
                comment.find("*/").map_or("", |end| &comment[end + 2..])
            } else {
                return self.source.len() - rest.len();
            };
        }
    }

    /// Where the name of a member starts that follows an object ending at `end`.
    fn member(&self, end: usize) -> usize {
        let operator = self.next_token(end);
        let length = self.source[operator..]
            .find(|c: char| !matches!(c, '?' | '*' | '.' | '@'))
            .unwrap_or(0);
        self.next_token(operator + length)
    }
}

impl Resolver<'_> {
    /// Marks an expression whose value the message of a failed assertion shows.
    pub(crate) fn record(&mut self, expr: &ast::Expr, resolved: Expr) -> Expr {
        let Some(assertion) = &mut self.assertion else {
            return resolved;
        };
        if assertion.code != self.current
            || matches!(resolved.kind, ExprKind::Class(_) | ExprKind::This)
        {
            return resolved;
        }
        let start = assertion.offset(expr.span.start);
        let end = |expr: &ast::Expr| assertion.offset(expr.span.end);
        let offset = match &expr.kind {
            E::Name(_) | E::New { .. } | E::Unary(..) | E::Call { target: None, .. } => start,
            E::CallValue { callee, .. } if matches!(callee.kind, E::Name(_)) => start,
            E::Property { object, .. }
            | E::Attribute { object, .. }
            | E::Call {
                target: Some(object),
                ..
            } => assertion.member(end(object)),
            E::Index { object, .. } => assertion.next_token(end(object)),
            E::Binary(_, left, _)
            | E::And(left, _)
            | E::Or(left, _)
            | E::InstanceOf { value: left, .. } => assertion.next_token(end(left)),
            E::Assign {
                op: None, target, ..
            } if matches!(target.kind, E::Name(_)) => assertion.next_token(end(target)),
            E::Assign { .. } | E::ElvisAssign(..) | E::Step { .. } => {
                assertion.missing = Some(
                    "the message of a failed `assert` with `++`, `--` or an assignment \
                     other than `x = y`",
                );
                return resolved;
            }
            E::Computed { .. } => {
                assertion.missing =
                    Some("the message of a failed `assert` with a computed member name");
                return resolved;
            }
            _ => return resolved,
        };
        let span = resolved.span;
        let kind = ExprKind::Record(assertion.column(offset), Box::new(resolved));
        Expr { kind, span }
    }

    /// An expression as Groovy's `getText` writes it, or `None` if that is not
    /// known here.
    pub(crate) fn source_text(&self, expr: &ast::Expr) -> Option<String> {
        let text = |expr: &ast::Expr| self.source_text(expr);
        let list = |list: &[ast::Expr]| {
            let texts: Option<Vec<_>> = list.iter().map(text).collect();
            Some(texts?.join(", "))
        };
        let class = |ty: &ast::TypeRef| Some(self.find_class(&ty.name)?.name());
        // The type as it is written: `int[]`, not `[I`.
        let written = |ty: &ast::TypeRef| {
            let item = ty.name.trim_end_matches("[]");
            let dimensions = &ty.name[item.len()..];
            Some(format!("{}{dimensions}", self.find_class(item)?.name()))
        };
        Some(match &expr.kind {
            E::Literal(literal) => match literal {
                Literal::Null => "null".into(),
                Literal::Boolean(value) => value.to_string(),
                Literal::Integer(value) => value.to_string(),
                Literal::Long(value) => value.to_string(),
                Literal::Float(value) => float_to_string(*value),
                Literal::Double(value) => double_to_string(*value),
                Literal::BigDecimal(text) if text.contains(['e', 'E']) => return None,
                Literal::BigInteger(text) | Literal::BigDecimal(text) | Literal::String(text) => {
                    text.clone()
                }
            },
            E::GString { texts, values } => {
                let mut out = texts[0].clone();
                for (value, after) in values.iter().zip(&texts[1..]) {
                    let shown = text(value)?;
                    match self.variable_name(value) {
                        Some(name) => out += &format!("${name}"),
                        None => out += &format!("${{{shown}}}"),
                    }
                    out += after;
                }
                out
            }
            E::Name(_) if self.imported_target(expr).is_some() => return None,
            E::Name(name) => match self.class_name(expr) {
                Some(class) => class.to_owned(),
                None => name.clone(),
            },
            E::This => "this".into(),
            E::Property {
                object,
                name,
                access,
            } => match self.class_name(expr).or_else(|| {
                let class = self.class_name(object);
                class.filter(|_| name == "class")
            }) {
                Some(class) => class.to_owned(),
                None => {
                    let dot = match access {
                        Access::Plain => ".",
                        Access::Safe => "?.",
                        Access::Spread => "*?.",
                    };
                    format!("{}{dot}{name}", text(object)?)
                }
            },
            E::Attribute {
                object,
                name,
                access: Access::Plain,
            } => format!("{}.@{name}", text(object)?),
            E::Index {
                object,
                index,
                safe,
            } => {
                let open = if *safe { "?[" } else { "[" };
                format!("{}{open}{}]", text(object)?, text(index)?)
            }
            E::Call {
                target: Some(object),
                name,
                args,
                access,
            } => {
                let dot = match access {
                    Access::Plain => ".",
                    Access::Safe => "?.",
                    Access::Spread => "*.",
                };
                format!("{}{dot}{name}({})", text(object)?, list(args)?)
            }
            E::Call {
                target: None,
                name,
                args,
                ..
            } => match self.scope.find(name) {
                Some(_) => format!("{name}.call({})", list(args)?),
                None if self.imported_method(name, args.len(), expr.span).is_some() => {
                    return None;
                }
                None => match self.static_owner(name) {
                    Some(class) => format!("{}.{name}({})", class.name(), list(args)?),
                    None => format!("this.{name}({})", list(args)?),
                },
            },
            E::CallValue { callee, args } => match callee.kind {
                E::Name(ref name) => format!("{name}.call({})", list(args)?),
                _ => return None,
            },
            E::List(items) => format!("[{}]", list(items)?),
            E::Map(entries) if entries.is_empty() => "[:]".into(),
            E::Map(entries) => {
                let entries = entries.iter().map(|entry| match entry {
                    MapEntry::Pair(key, value) => Some(format!("{}:{}", text(key)?, text(value)?)),
                    MapEntry::Spread(_) => None,
                });
                format!("[{}]", entries.collect::<Option<Vec<_>>>()?.join(", "))
            }
            E::Spread(value) => format!("*{}", text(value)?),
            E::Closure(closure) => match &closure.params {
                None => "{ ... }".into(),
                Some(params) => {
                    let params = params.iter().map(|param| {
                        let class = match &param.ty {
                            Some(ty) => written(ty)?,
                            None => Class::Object.name().to_owned(),
                        };
                        let plain = param.default.is_none();
                        plain.then(|| format!("{class} {}", param.name))
                    });
                    let params = params.collect::<Option<Vec<_>>>()?.join(", ");
                    format!("{{ {params} -> ... }}")
                }
            },
            E::New {
                ty,
                args,
                body: None,
            } => format!("new {}({})", class(ty)?, list(args)?),
            E::NewArray { ty, sizes } => {
                let class = written(ty)?;
                let item = class.trim_end_matches("[]");
                let missing = &class[item.len() + 2 * sizes.len()..];
                let sizes: Option<Vec<_>> = sizes.iter().map(text).collect();
                format!("new {item}[{}]{missing}", sizes?.join("]["))
            }
            E::Unary(op, value) => {
                let sign = match op {
                    UnaryOp::Not => '!',
                    UnaryOp::Minus => '-',
                    UnaryOp::Plus => '+',
                    UnaryOp::BitNot => '~',
                };
                format!("{sign}({})", text(value)?)
            }
            E::Binary(op, left, right) => {
                format!("({} {} {})", text(left)?, symbol(*op), text(right)?)
            }
            E::And(left, right) => format!("({} && {})", text(left)?, text(right)?),
            E::Or(left, right) => format!("({} || {})", text(left)?, text(right)?),
            E::Ternary(condition, then, otherwise) => {
                let (then, otherwise) = (text(then)?, text(otherwise)?);
                format!("({}) ? {then} : {otherwise}", text(condition)?)
            }
            E::Elvis(value, otherwise) => {
                let value = text(value)?;
                format!("({value}) ? {value} : {}", text(otherwise)?)
            }
            E::Step {
                prefix,
                increment,
                target,
            } => {
                let sign = if *increment { "++" } else { "--" };
                match prefix {
                    true => format!("({sign}{})", text(target)?),
                    false => format!("({}{sign})", text(target)?),
                }
            }
            // It may be `new int[]{1}`, which Groovy shows in another way.
            E::Cast(ty, value) if ty.name.ends_with("[]") && matches!(value.kind, E::List(_)) => {
                return None;
            }
            E::Cast(ty, value) => format!("({}) {}", written(ty)?, text(value)?),
            E::As(value, ty) => format!("{} as {}", text(value)?, written(ty)?),
            E::InstanceOf { value, ty, negated } => {
                let not = if *negated { "!" } else { "" };
                format!("({} {not}instanceof {})", text(value)?, class(ty)?)
            }
            E::Range {
                from,
                to,
                exclude_from,
                exclude_to,
            } => {
                let after = if *exclude_from { "<" } else { "" };
                let before = if *exclude_to { "<" } else { "" };
                format!("({}{after}..{before}{})", text(from)?, text(to)?)
            }
            _ => return None,
        })
    }

    fn variable_name<'e>(&self, expr: &'e ast::Expr) -> Option<&'e str> {
        match &expr.kind {
            E::Name(name) if self.class_name(expr).is_none() => Some(name),
            _ => None,
        }
    }

    /// The class around this code if it has a static method of this name.
    fn static_owner(&self, name: &str) -> Option<Class> {
        let code = &self.classes[self.context.class?];
        let is_it = |method: &hir::Method| method.is_static && method.function.name == name;
        code.methods.iter().any(is_it).then_some(code.class)
    }

    fn class_name(&self, expr: &ast::Expr) -> Option<&'static str> {
        self.qualified_class(expr).map(|class| class.name())
    }
}

/// The names in a condition whose values the message shows.
pub(crate) fn names(condition: &ast::Expr) -> Vec<&ast::Expr> {
    match &condition.kind {
        E::Name(_) | E::This => vec![condition],
        E::Unary(UnaryOp::Not, value) | E::InstanceOf { value, .. } => names(value),
        E::Binary(_, left, right)
        | E::And(left, right)
        | E::Or(left, right)
        | E::Index {
            object: left,
            index: right,
            ..
        } => [names(left), names(right)].concat(),
        _ => Vec::new(),
    }
}

pub(crate) fn name_text(name: &ast::Expr) -> String {
    match &name.kind {
        E::Name(name) => name.clone(),
        _ => "this".into(),
    }
}

fn symbol(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::Add => "+",
        BinaryOp::Subtract => "-",
        BinaryOp::Multiply => "*",
        BinaryOp::Divide => "/",
        BinaryOp::Remainder => "%",
        BinaryOp::Power => "**",
        BinaryOp::ShiftLeft => "<<",
        BinaryOp::ShiftRight => ">>",
        BinaryOp::ShiftRightUnsigned => ">>>",
        BinaryOp::BitAnd => "&",
        BinaryOp::BitOr => "|",
        BinaryOp::BitXor => "^",
        BinaryOp::Equal => "==",
        BinaryOp::NotEqual => "!=",
        BinaryOp::Less => "<",
        BinaryOp::LessEqual => "<=",
        BinaryOp::Greater => ">",
        BinaryOp::GreaterEqual => ">=",
        BinaryOp::Compare => "<=>",
        BinaryOp::In => "in",
        BinaryOp::NotIn => "!in",
        BinaryOp::Find => "=~",
        BinaryOp::Match => "==~",
    }
}
