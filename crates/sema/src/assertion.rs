//! The values that the message of a failed power assertion shows.

use rustgroovy_ast::{self as ast, ExprKind as E};

use crate::hir::{Expr, ExprKind};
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
            E::Assign { .. } | E::Step { .. } => {
                assertion.missing = Some(
                    "the message of a failed `assert` with `++`, `--` or an assignment \
                     other than `x = y`",
                );
                return resolved;
            }
            _ => return resolved,
        };
        let span = resolved.span;
        let kind = ExprKind::Record(assertion.column(offset), Box::new(resolved));
        Expr { kind, span }
    }
}
