use rustgroovy_ast::{Expr, ExprKind, Literal};
use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_lexer::{Symbol, TokenKind};

use crate::{Parser, Result};

impl Parser<'_> {
    /// The value of a whole number. The sign matters, because `-2147483648`
    /// is an Integer although `2147483648` is not.
    pub(crate) fn integer(
        digits: &str,
        radix: u32,
        suffix: Option<char>,
        negative: bool,
        span: Span,
    ) -> Result<Literal> {
        let value = i128::from_str_radix(digits, radix)
            .ok()
            .map(|value| if negative { -value } else { value });
        let too_large = || Diagnostic::invalid("number too large for its type", span);
        let big = || match value {
            Some(value) => Ok(Literal::BigInteger(value.to_string())),
            None if radix == 10 => {
                let sign = if negative { "-" } else { "" };
                Ok(Literal::BigInteger(format!("{sign}{digits}")))
            }
            None => Err(Diagnostic::unsupported(
                "numbers this large in this base",
                span,
            )),
        };
        // Bits that do not fit a positive number make a negative one.
        let wrap = |bits: u32| match (value, suffix) {
            (Some(v), Some(_)) if radix != 10 && v > 0 && v >> bits == 0 => {
                Some(v << (128 - bits) >> (128 - bits))
            }
            _ => value,
        };
        let int = value.and_then(|v| i32::try_from(v).ok());
        let long = value.and_then(|v| i64::try_from(v).ok());
        match suffix {
            Some('I') => wrap(32)
                .and_then(|v| i32::try_from(v).ok())
                .map(Literal::Integer)
                .ok_or_else(too_large),
            Some('L') => wrap(64)
                .and_then(|v| i64::try_from(v).ok())
                .map(Literal::Long)
                .ok_or_else(too_large),
            Some(_) => big(),
            None => match (int, long) {
                (Some(int), _) => Ok(Literal::Integer(int)),
                (None, Some(long)) => Ok(Literal::Long(long)),
                (None, None) => big(),
            },
        }
    }

    pub(crate) fn decimal(text: String, suffix: Option<char>, span: Span) -> Result<Literal> {
        // Rust and Java both round to the nearest value.
        let invalid = || Diagnostic::invalid("invalid number", span);
        match suffix {
            Some('F') => {
                let value: f32 = text.parse().map_err(|_| invalid())?;
                if value.is_infinite() {
                    return Err(invalid());
                }
                Ok(Literal::Float(value))
            }
            Some('D') => {
                let value: f64 = text.parse().map_err(|_| invalid())?;
                if value.is_infinite() {
                    return Err(invalid());
                }
                Ok(Literal::Double(value))
            }
            _ => Ok(Literal::BigDecimal(text)),
        }
    }

    /// Parses the rest of a string whose first part was just taken.
    pub(crate) fn gstring(&mut self, first: String, start: Span) -> Result<Expr> {
        let mut texts = vec![first];
        let mut values = Vec::new();
        loop {
            values.push(self.embedded()?);
            let token = self.token().clone();
            let (text, last) = match token.kind {
                TokenKind::GStringMiddle(text) => (text, false),
                TokenKind::GStringEnd(text) => (text, true),
                _ => return Err(self.unexpected()),
            };
            self.advance();
            texts.push(text);
            if last {
                return Ok(Expr {
                    kind: ExprKind::GString { texts, values },
                    span: self.span_since(start),
                });
            }
        }
    }

    fn embedded(&mut self) -> Result<Expr> {
        if self.is_symbol(Symbol::BraceOpen) && self.is_symbol_ahead(1, Symbol::Arrow) {
            // The string calls the closure whenever its text is needed.
            let start = self.span();
            let kind = ExprKind::Closure(self.closure()?);
            let span = self.span_since(start);
            return Ok(Expr { kind, span });
        }
        if !self.eat(Symbol::BraceOpen) {
            // The lexer only produces dotted names here.
            return self.postfix();
        }
        if self.is_symbol(Symbol::BraceClose) {
            let span = self.span();
            self.advance();
            return Ok(Expr {
                kind: ExprKind::Literal(Literal::Null),
                span,
            });
        }
        if !self.expression_starts() {
            return self.unsupported("statements in a string");
        }
        let value = self.statement_expression()?;
        if self.is_symbol(Symbol::Arrow) {
            return self.unsupported("closures with parameters in strings");
        }
        if self.is_symbol(Symbol::Semicolon) || self.token().newline_before {
            if self.is_symbol(Symbol::BraceClose) {
                self.advance();
                return Ok(value);
            }
            return self.unsupported("several statements in a string");
        }
        self.expect(Symbol::BraceClose)?;
        Ok(value)
    }
}
