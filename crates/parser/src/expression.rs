use rustgroovy_ast::{BinaryOp, Expr, ExprKind, Literal, TypeRef, UnaryOp};
use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_lexer::{Keyword, Symbol, TokenKind};

use crate::{Parser, RECURSION, Result};

/// Operator precedence, from loosest to tightest.
mod level {
    pub const ASSIGN: u8 = 1;
    pub const CONDITIONAL: u8 = 2;
    pub const IMPLIES: u8 = 3;
    pub const OR: u8 = 4;
    pub const AND: u8 = 5;
    pub const BIT_OR: u8 = 6;
    pub const BIT_XOR: u8 = 7;
    pub const BIT_AND: u8 = 8;
    pub const REGEX: u8 = 9;
    pub const EQUALITY: u8 = 10;
    pub const RELATION: u8 = 11;
    pub const SHIFT: u8 = 12;
    pub const SUM: u8 = 13;
    pub const PRODUCT: u8 = 14;
    pub const SIGN: u8 = 15;
    pub const POWER: u8 = 16;
    pub const NOT: u8 = 17;
}

#[derive(Clone, Copy)]
enum Infix {
    Binary(BinaryOp),
    And,
    Or,
    Assign(Option<BinaryOp>),
    Conditional,
    Elvis,
    Range {
        exclude_from: bool,
        exclude_to: bool,
    },
    InstanceOf {
        negated: bool,
    },
    As,
    Unsupported(&'static str),
}

impl Parser<'_> {
    /// Parses an expression that may be a call without parentheses, such as
    /// `println x`.
    pub(crate) fn statement_expression(&mut self) -> Result<Expr> {
        let start = self.span();
        let first = self.at;
        let expr = self.expression()?;
        if !self.argument_starts() {
            return Ok(expr);
        }

        let is_call = matches!(expr.kind, ExprKind::Call { .. });
        // `(name) 1` is not a call, but `(a).name 1` is.
        let ends_with_name = !matches!(
            self.tokens[self.at - 1].kind,
            TokenKind::Symbol(Symbol::ParenClose)
        );
        let (target, name, safe) = match expr.kind {
            ExprKind::Name(name) if self.at == first + 1 => (None, name, false),
            ExprKind::Property { object, name, safe } if ends_with_name => {
                (Some(object), name, safe)
            }
            _ if is_call => return self.unsupported("chains of calls without parentheses"),
            _ => return self.unsupported("calling the result of an expression"),
        };
        let mut args = vec![self.argument()?];
        while self.eat(Symbol::Comma) {
            args.push(self.argument()?);
        }
        if self.argument_starts() {
            return self.unsupported("chains of calls without parentheses");
        }
        Ok(Expr {
            kind: ExprKind::Call {
                target,
                name,
                args,
                safe,
            },
            span: self.span_since(start),
        })
    }

    /// Whether the argument of a call without parentheses starts here.
    pub(crate) fn argument_starts(&self) -> bool {
        use Keyword::*;
        if self.token().newline_before {
            return false;
        }
        match &self.token().kind {
            TokenKind::Keyword(k) => {
                matches!(k, False | New | Null | Super | This | True) || self.at_primitive(0)
            }
            TokenKind::Symbol(s) => matches!(s, Symbol::Not | Symbol::BitNot | Symbol::Increment),
            TokenKind::GStringMiddle(_) | TokenKind::GStringEnd(_) | TokenKind::End => false,
            _ => true,
        }
    }

    /// Whether the next token can start an expression.
    pub(crate) fn expression_starts(&self) -> bool {
        use Keyword::*;
        match self.token().kind {
            TokenKind::Keyword(k) => {
                matches!(k, False | New | Null | Super | Switch | This | True | Void)
                    || self.at_primitive(0)
            }
            TokenKind::Symbol(s) => s != Symbol::Semicolon,
            _ => true,
        }
    }

    pub(crate) fn expression(&mut self) -> Result<Expr> {
        self.binary(0)
    }

    /// Parses operators that bind at least as tightly as `minimum`.
    fn binary(&mut self, minimum: u8) -> Result<Expr> {
        let depth = self.depth;
        self.deepen(RECURSION)?;
        let start = self.span();
        let mut left = self.prefix()?;
        while let Some((infix, level, length)) = self.infix() {
            if level < minimum {
                break;
            }
            // Chains like `a + b + c` nest to the left without recursion here.
            self.deepen(1)?;
            let operator = self.span();
            if let Infix::Unsupported(feature) = infix {
                return self.unsupported(feature);
            }
            for _ in 0..length {
                self.advance();
            }
            let kind = self.infix_rest(infix, level, left, operator)?;
            let span = self.span_since(start);
            left = Expr { kind, span };
        }
        self.depth = depth;
        Ok(left)
    }

    fn infix_rest(
        &mut self,
        infix: Infix,
        level: u8,
        left: Expr,
        operator: Span,
    ) -> Result<ExprKind> {
        let left_span = left.span;
        let left = Box::new(left);
        Ok(match infix {
            Infix::Binary(op) => ExprKind::Binary(op, left, self.operand(level + 1)?),
            Infix::And => ExprKind::And(left, self.operand(level + 1)?),
            Infix::Or => ExprKind::Or(left, self.operand(level + 1)?),
            Infix::Range {
                exclude_from,
                exclude_to,
            } => ExprKind::Range {
                from: left,
                to: self.operand(level + 1)?,
                exclude_from,
                exclude_to,
            },
            Infix::Elvis => ExprKind::Elvis(left, self.operand(level)?),
            Infix::Conditional => {
                let then = self.operand(0)?;
                self.expect(Symbol::Colon)?;
                ExprKind::Ternary(left, then, self.operand(level)?)
            }
            Infix::Assign(op) => {
                if matches!(&left.kind, ExprKind::Call { name, .. } if name == "var") {
                    return Err(Diagnostic::unsupported("multiple assignment", left_span));
                }
                check_target(&left, left_span)?;
                if self.is_parenthesized(&left) {
                    // `(a) = b` assigns the first element of `b`.
                    return Err(Diagnostic::unsupported("multiple assignment", left_span));
                }
                let value = Box::new(self.statement_expression()?);
                ExprKind::Assign {
                    op,
                    target: left,
                    value,
                }
            }
            Infix::InstanceOf { negated } => {
                let ty = self.right_type()?;
                if self.name_ahead(0).is_some() && !self.token().newline_before {
                    return self.unsupported("`instanceof` with a variable");
                }
                ExprKind::InstanceOf {
                    value: left,
                    ty,
                    negated,
                }
            }
            Infix::As => ExprKind::As(left, self.right_type()?),
            Infix::Unsupported(feature) => return Err(Diagnostic::unsupported(feature, operator)),
        })
    }

    pub(crate) fn is_parenthesized(&self, expr: &Expr) -> bool {
        let text = &self.source[std::ops::Range::from(expr.span)];
        match expr.kind {
            ExprKind::Name(_) => text.starts_with('('),
            // `(a).b` ends with a name, `(a.b)` does not.
            ExprKind::Property { .. } | ExprKind::Index { .. } | ExprKind::Assign { .. } => {
                text.starts_with('(') && text.ends_with(')')
            }
            _ => false,
        }
    }

    fn operand(&mut self, minimum: u8) -> Result<Box<Expr>> {
        self.binary(minimum).map(Box::new)
    }

    fn right_type(&mut self) -> Result<TypeRef> {
        if !matches!(
            self.token().kind,
            TokenKind::Keyword(_) | TokenKind::Name(_)
        ) && self.argument_starts()
        {
            return self.unsupported("types written as expressions");
        }
        self.type_ref()
    }

    /// The operator that starts here, its level and its number of tokens.
    fn infix(&self) -> Option<(Infix, u8, usize)> {
        use BinaryOp as Op;
        use Infix::{Assign, Binary, Unsupported};

        let one = |infix, level| Some((infix, level, 1));
        let symbol = match &self.token().kind {
            TokenKind::Symbol(symbol) => *symbol,
            TokenKind::Keyword(Keyword::In) => return one(Binary(Op::In), level::RELATION),
            TokenKind::Keyword(Keyword::As) => return one(Infix::As, level::RELATION),
            TokenKind::Keyword(Keyword::Instanceof) => {
                return one(Infix::InstanceOf { negated: false }, level::RELATION);
            }
            _ => return None,
        };
        // These can also start a statement, so they must be on the same line.
        let same_line = !self.token().newline_before;
        match symbol {
            Symbol::Plus if same_line => one(Binary(Op::Add), level::SUM),
            Symbol::Minus if same_line => one(Binary(Op::Subtract), level::SUM),
            Symbol::Power if same_line => one(Binary(Op::Power), level::POWER),
            Symbol::Star => one(Binary(Op::Multiply), level::PRODUCT),
            Symbol::Slash => one(Binary(Op::Divide), level::PRODUCT),
            Symbol::Percent => one(Binary(Op::Remainder), level::PRODUCT),
            Symbol::ShiftLeft => one(Binary(Op::ShiftLeft), level::SHIFT),
            Symbol::Greater => Some(self.greater()),
            Symbol::Range => one(range(false, false), level::SHIFT),
            Symbol::RangeExclusiveRight => one(range(false, true), level::SHIFT),
            Symbol::RangeExclusiveLeft => one(range(true, false), level::SHIFT),
            Symbol::RangeExclusive => one(range(true, true), level::SHIFT),
            Symbol::Less => one(Binary(Op::Less), level::RELATION),
            Symbol::LessEqual => one(Binary(Op::LessEqual), level::RELATION),
            Symbol::GreaterEqual => one(Binary(Op::GreaterEqual), level::RELATION),
            Symbol::Not if self.is_keyword_ahead(1, Keyword::In) => {
                Some((Binary(Op::NotIn), level::RELATION, 2))
            }
            Symbol::Not if self.is_keyword_ahead(1, Keyword::Instanceof) => {
                Some((Infix::InstanceOf { negated: true }, level::RELATION, 2))
            }
            Symbol::Equal => one(Binary(Op::Equal), level::EQUALITY),
            Symbol::NotEqual => one(Binary(Op::NotEqual), level::EQUALITY),
            Symbol::Spaceship => one(Binary(Op::Compare), level::EQUALITY),
            Symbol::Identical | Symbol::NotIdentical => {
                one(Unsupported("`===` and `!==`"), level::EQUALITY)
            }
            Symbol::RegexFind | Symbol::RegexMatch => {
                one(Unsupported("regular expressions"), level::REGEX)
            }
            Symbol::BitAnd => one(Binary(Op::BitAnd), level::BIT_AND),
            Symbol::Caret => one(Binary(Op::BitXor), level::BIT_XOR),
            Symbol::BitOr => one(Binary(Op::BitOr), level::BIT_OR),
            Symbol::And => one(Infix::And, level::AND),
            Symbol::Or => one(Infix::Or, level::OR),
            Symbol::Implies => one(Unsupported("`==>`"), level::IMPLIES),
            Symbol::Question => one(Infix::Conditional, level::CONDITIONAL),
            Symbol::Elvis => one(Infix::Elvis, level::CONDITIONAL),
            Symbol::Assign => one(Assign(None), level::ASSIGN),
            Symbol::AddAssign => one(Assign(Some(Op::Add)), level::ASSIGN),
            Symbol::SubtractAssign => one(Assign(Some(Op::Subtract)), level::ASSIGN),
            Symbol::MultiplyAssign => one(Assign(Some(Op::Multiply)), level::ASSIGN),
            Symbol::DivideAssign => one(Assign(Some(Op::Divide)), level::ASSIGN),
            Symbol::RemainderAssign => one(Assign(Some(Op::Remainder)), level::ASSIGN),
            Symbol::PowerAssign => one(Assign(Some(Op::Power)), level::ASSIGN),
            Symbol::AndAssign => one(Assign(Some(Op::BitAnd)), level::ASSIGN),
            Symbol::OrAssign => one(Assign(Some(Op::BitOr)), level::ASSIGN),
            Symbol::XorAssign => one(Assign(Some(Op::BitXor)), level::ASSIGN),
            Symbol::ShiftLeftAssign => one(Assign(Some(Op::ShiftLeft)), level::ASSIGN),
            Symbol::ShiftRightAssign => one(Assign(Some(Op::ShiftRight)), level::ASSIGN),
            Symbol::ShiftRightUnsignedAssign => {
                one(Assign(Some(Op::ShiftRightUnsigned)), level::ASSIGN)
            }
            Symbol::ElvisAssign => one(Unsupported("`?=`"), level::ASSIGN),
            _ => None,
        }
    }

    /// `>`, or a shift made of `>` tokens without space between them.
    fn greater(&self) -> (Infix, u8, usize) {
        let joined = |offset: usize| {
            self.is_symbol_ahead(offset, Symbol::Greater)
                && self.ahead(offset).span.start == self.ahead(offset - 1).span.end
        };
        let (op, level, length) = match (joined(1), joined(2)) {
            (true, true) => (BinaryOp::ShiftRightUnsigned, level::SHIFT, 3),
            (true, false) => (BinaryOp::ShiftRight, level::SHIFT, 2),
            (false, _) => (BinaryOp::Greater, level::RELATION, 1),
        };
        (Infix::Binary(op), level, length)
    }

    fn prefix(&mut self) -> Result<Expr> {
        let start = self.span();
        let TokenKind::Symbol(symbol) = self.token().kind else {
            return self.postfix();
        };
        let kind = match symbol {
            Symbol::Not => self.unary(UnaryOp::Not, level::NOT)?,
            Symbol::BitNot => {
                if matches!(
                    self.ahead(1).kind,
                    TokenKind::String(_) | TokenKind::GStringStart(_)
                ) {
                    return self.unsupported("regular expressions");
                }
                self.unary(UnaryOp::BitNot, level::NOT)?
            }
            Symbol::Plus => self.unary(UnaryOp::Plus, level::SIGN)?,
            Symbol::Minus => match self.negative_number()? {
                Some(literal) => ExprKind::Literal(literal),
                None => self.unary(UnaryOp::Minus, level::SIGN)?,
            },
            Symbol::Increment | Symbol::Decrement => {
                self.advance();
                let target = self.operand(level::SIGN)?;
                check_step(&target)?;
                ExprKind::Step {
                    prefix: true,
                    increment: symbol == Symbol::Increment,
                    target,
                }
            }
            Symbol::ParenOpen if self.casts_call_of_in() => {
                return self.unsupported("`(x) in (y)`, which Groovy takes for a cast");
            }
            Symbol::ParenOpen if self.casts_to_intersection() => {
                return self.unsupported("`(x & y)` before a value, which Groovy takes for a cast");
            }
            Symbol::ParenOpen if self.cast_starts() => {
                self.advance();
                let ty = self.type_ref()?;
                self.expect(Symbol::ParenClose)?;
                let depth = self.depth;
                self.deepen(RECURSION)?;
                // Only prefix operators and other casts bind as tightly.
                let value = self.prefix()?;
                self.depth = depth;
                ExprKind::Cast(ty, Box::new(value))
            }
            _ => return self.postfix(),
        };
        Ok(Expr {
            kind,
            span: self.span_since(start),
        })
    }

    fn unary(&mut self, op: UnaryOp, level: u8) -> Result<ExprKind> {
        self.advance();
        Ok(ExprKind::Unary(op, self.operand(level)?))
    }

    /// Takes a `-` and a number, if they form a literal by themselves.
    fn negative_number(&mut self) -> Result<Option<Literal>> {
        let binds_tighter = matches!(
            self.ahead(2).kind,
            TokenKind::Symbol(
                Symbol::Dot
                    | Symbol::SafeDot
                    | Symbol::SpreadDot
                    | Symbol::SafeChainDot
                    | Symbol::MethodPointer
                    | Symbol::MethodReference
                    | Symbol::BracketOpen
                    | Symbol::SafeIndex
                    | Symbol::ParenOpen
                    | Symbol::BraceOpen
                    | Symbol::Increment
                    | Symbol::Decrement
                    | Symbol::Power
            )
        );
        if binds_tighter {
            return Ok(None);
        }
        let span = self.span().to(self.ahead(1).span);
        let literal = match &self.ahead(1).kind {
            TokenKind::Integer {
                digits,
                radix,
                suffix,
            } => Self::integer(digits, *radix, *suffix, true, span)?,
            TokenKind::Decimal { text, suffix } => {
                Self::decimal(format!("-{text}"), *suffix, span)?
            }
            _ => return Ok(None),
        };
        self.advance();
        self.advance();
        Ok(Some(literal))
    }

    /// Whether this is `(x) in (y)`. Groovy reads it as a cast of a call to a
    /// method named `in`.
    fn casts_call_of_in(&self) -> bool {
        let mut length = 1;
        while self.is_symbol_ahead(1 + length, Symbol::Dot) {
            length += 2;
        }
        self.name_ahead(length).is_some()
            && self.is_symbol_ahead(length + 1, Symbol::ParenClose)
            && self.is_keyword_ahead(length + 2, Keyword::In)
            && self.is_symbol_ahead(length + 3, Symbol::ParenOpen)
    }

    /// Whether this is `(x & y)` in front of a value. Groovy reads it as a cast
    /// to several types.
    fn casts_to_intersection(&self) -> bool {
        let mut length = 0;
        loop {
            length += 1;
            while self.is_symbol_ahead(1 + length, Symbol::Dot) {
                length += 2;
            }
            if self.name_ahead(length).is_none() {
                return false;
            }
            length += 1;
            if !self.is_symbol_ahead(length, Symbol::BitAnd) {
                break;
            }
        }
        let is_operator = [Keyword::As, Keyword::In]
            .iter()
            .any(|keyword| self.is_keyword_ahead(length + 1, *keyword));
        length > 2
            && self.is_symbol_ahead(length, Symbol::ParenClose)
            && (is_operator || self.castable(length + 1))
    }

    /// Whether `(` starts a cast. Groovy decides this by the case of the name.
    fn cast_starts(&self) -> bool {
        let length = if self.at_primitive(1) {
            1
        } else {
            let mut length = 1;
            while self.is_symbol_ahead(1 + length, Symbol::Dot) {
                length += 2;
            }
            match self.name_ahead(length) {
                Some(name) if name.starts_with(char::is_uppercase) => length,
                _ => return false,
            }
        };
        self.is_symbol_ahead(length + 1, Symbol::ParenClose) && self.castable(length + 2)
    }

    /// Whether the value of a cast can start at the token this far ahead.
    fn castable(&self, at: usize) -> bool {
        let next = self.ahead(at);
        !next.newline_before
            && match &next.kind {
                TokenKind::Keyword(k) => {
                    use Keyword::*;
                    matches!(k, False | New | Null | Super | This | True)
                }
                TokenKind::Symbol(Symbol::Not) => {
                    !self.is_keyword_ahead(at + 1, Keyword::In)
                        && !self.is_keyword_ahead(at + 1, Keyword::Instanceof)
                }
                TokenKind::Symbol(s) => matches!(
                    s,
                    Symbol::ParenOpen
                        | Symbol::BracketOpen
                        | Symbol::BraceOpen
                        | Symbol::Plus
                        | Symbol::Minus
                        | Symbol::BitNot
                        | Symbol::Increment
                        | Symbol::Decrement
                ),
                TokenKind::GStringMiddle(_) | TokenKind::GStringEnd(_) | TokenKind::End => false,
                _ => true,
            }
    }

    /// Parses a value with everything attached to it: properties, calls,
    /// indexes and a final `++` or `--`.
    pub(crate) fn postfix(&mut self) -> Result<Expr> {
        let depth = self.depth;
        let start = self.span();
        let mut expr = self.primary()?;
        loop {
            self.deepen(1)?;
            let TokenKind::Symbol(symbol) = self.token().kind else {
                break;
            };
            let same_line = !self.token().newline_before;
            let kind = match symbol {
                Symbol::Dot | Symbol::SafeDot => {
                    self.advance();
                    self.member(expr, symbol == Symbol::SafeDot)?
                }
                Symbol::BracketOpen if same_line => {
                    self.advance();
                    self.index(expr)?
                }
                Symbol::Increment | Symbol::Decrement if same_line => {
                    check_step(&expr)?;
                    self.advance();
                    expr = Expr {
                        kind: ExprKind::Step {
                            prefix: false,
                            increment: symbol == Symbol::Increment,
                            target: Box::new(expr),
                        },
                        span: self.span_since(start),
                    };
                    break;
                }
                Symbol::ParenOpen if same_line => match expr.kind {
                    ExprKind::Name(name) if name == "await" => {
                        return Err(Diagnostic::unsupported("`await`", expr.span));
                    }
                    ExprKind::Name(name) if self.span_since(start) == expr.span => ExprKind::Call {
                        target: None,
                        name,
                        args: self.arguments()?,
                        safe: false,
                    },
                    _ => return self.unsupported("calling the result of an expression"),
                },
                // A closure on the next line still belongs to this expression.
                Symbol::BraceOpen => return self.unsupported("closures"),
                Symbol::SpreadDot => return self.unsupported("`*.`"),
                Symbol::SafeChainDot => return self.unsupported("`??.`"),
                Symbol::MethodPointer | Symbol::MethodReference => {
                    return self.unsupported("method references");
                }
                Symbol::SafeIndex if same_line => return self.unsupported("`?[`"),
                _ => break,
            };
            expr = Expr {
                kind,
                span: self.span_since(start),
            };
        }
        self.depth = depth;
        Ok(expr)
    }

    fn member(&mut self, object: Expr, safe: bool) -> Result<ExprKind> {
        let object = Box::new(object);
        let name = match self.token().kind.clone() {
            TokenKind::Name(name) | TokenKind::String(name) => name,
            TokenKind::GStringStart(_) | TokenKind::Symbol(Symbol::ParenOpen) => {
                return self.unsupported("computed member names");
            }
            TokenKind::Symbol(Symbol::At) => return self.unsupported("direct field access"),
            TokenKind::Symbol(Symbol::Less) => return self.unsupported("generic types"),
            TokenKind::Symbol(Symbol::BraceOpen) => return self.unsupported("closures"),
            TokenKind::Keyword(Keyword::New | Keyword::This | Keyword::Super) => {
                return self.unsupported("classes");
            }
            _ => return Err(self.unexpected().with_help("expected a name")),
        };
        self.advance();
        self.reject_type_arguments()?;
        if self.is_symbol(Symbol::ParenOpen) && !self.token().newline_before {
            let args = self.arguments()?;
            return Ok(ExprKind::Call {
                target: Some(object),
                name,
                args,
                safe,
            });
        }
        Ok(ExprKind::Property { object, name, safe })
    }

    /// Reports `A<B>` where it cannot be a comparison.
    fn reject_type_arguments(&self) -> Result<()> {
        use Symbol::{Dot, MethodPointer, MethodReference, ParenClose};
        let follows = self
            .after_type_arguments(0)
            .map(|end| &self.ahead(end).kind);
        if let Some(TokenKind::Symbol(Dot | MethodPointer | MethodReference | ParenClose)) = follows
        {
            return self.unsupported("generic types");
        }
        Ok(())
    }

    fn index(&mut self, object: Expr) -> Result<ExprKind> {
        if self.is_symbol(Symbol::BracketClose) || self.is_symbol(Symbol::Colon) {
            return self.unsupported("empty brackets after a value");
        }
        let index = self.argument()?;
        if self.is_symbol(Symbol::Comma) {
            return self.unsupported("several indexes at once");
        }
        self.expect(Symbol::BracketClose)?;
        Ok(ExprKind::Index {
            object: Box::new(object),
            index: Box::new(index),
        })
    }

    fn arguments(&mut self) -> Result<Vec<Expr>> {
        self.expect(Symbol::ParenOpen)?;
        let mut args = Vec::new();
        if self.eat(Symbol::ParenClose) {
            return Ok(args);
        }
        loop {
            args.push(self.argument()?);
            if self.eat(Symbol::ParenClose) {
                return Ok(args);
            }
            self.expect(Symbol::Comma)?;
            // A last comma without an argument is fine.
            if self.eat(Symbol::ParenClose) {
                return Ok(args);
            }
        }
    }

    fn argument(&mut self) -> Result<Expr> {
        if self.is_symbol(Symbol::Star) {
            return self.unsupported("the spread operator");
        }
        if self.is_symbol_ahead(1, Symbol::Colon) && !matches!(self.token().kind, TokenKind::End) {
            return self.unsupported("named arguments");
        }
        let expr = self.expression()?;
        if self.is_symbol(Symbol::Colon) {
            return self.unsupported("named arguments");
        }
        if self.is_symbol(Symbol::Arrow) {
            return self.unsupported("closures");
        }
        Ok(expr)
    }

    fn primary(&mut self) -> Result<Expr> {
        let token = self.token().clone();
        let literal = match token.kind {
            TokenKind::Integer {
                digits,
                radix,
                suffix,
            } => Self::integer(&digits, radix, suffix, false, token.span)?,
            TokenKind::Decimal { text, suffix } => Self::decimal(text, suffix, token.span)?,
            TokenKind::String(text) => Literal::String(text),
            TokenKind::GStringStart(text) => {
                self.advance();
                return self.gstring(text, token.span);
            }
            TokenKind::Name(name) => {
                self.advance();
                if self.is_symbol(Symbol::Arrow) {
                    return self.unsupported("closures");
                }
                self.reject_type_arguments()?;
                return Ok(Expr {
                    kind: ExprKind::Name(name),
                    span: token.span,
                });
            }
            TokenKind::Keyword(keyword) => match keyword {
                Keyword::Null => Literal::Null,
                Keyword::True => Literal::Boolean(true),
                Keyword::False => Literal::Boolean(false),
                Keyword::New => return self.unsupported("creating objects"),
                Keyword::This | Keyword::Super => return self.unsupported("`this` and `super`"),
                Keyword::Switch => return self.unsupported("switch expressions"),
                Keyword::As | Keyword::In => return self.unsupported("`as` and `in` as names"),
                _ if self.at_primitive(0) || keyword == Keyword::Void => {
                    return self.unsupported("primitive types as values");
                }
                _ => return Err(self.unexpected()),
            },
            TokenKind::Symbol(Symbol::ParenOpen) => return self.parenthesized(),
            TokenKind::Symbol(Symbol::BracketOpen) => {
                return self.unsupported("list and map literals");
            }
            TokenKind::Symbol(Symbol::BraceOpen) => return self.unsupported("closures"),
            _ => return Err(self.unexpected()),
        };
        self.advance();
        Ok(Expr {
            kind: ExprKind::Literal(literal),
            span: token.span,
        })
    }

    fn parenthesized(&mut self) -> Result<Expr> {
        let start = self.span();
        self.advance();
        if self.is_symbol(Symbol::ParenClose) && self.is_symbol_ahead(1, Symbol::Arrow) {
            return self.unsupported("closures");
        }
        let inner = self.statement_expression()?;
        if self.is_symbol(Symbol::Comma) {
            return self.unsupported("lambdas and multiple assignment");
        }
        self.expect(Symbol::ParenClose)?;
        if self.is_symbol(Symbol::Arrow) {
            return self.unsupported("closures");
        }
        if matches!(inner.kind, ExprKind::Binary(BinaryOp::BitAnd, ..)) && self.argument_starts() {
            return self.unsupported("casts to several types");
        }
        Ok(Expr {
            kind: inner.kind,
            span: self.span_since(start),
        })
    }
}

fn range(exclude_from: bool, exclude_to: bool) -> Infix {
    Infix::Range {
        exclude_from,
        exclude_to,
    }
}

/// Groovy also allows `++` on other values, which leaves them unchanged.
fn check_step(target: &Expr) -> Result<()> {
    check_target(target, target.span)
        .map_err(|error| Diagnostic::unsupported("`++` and `--` on this", error.span()))
}

fn check_target(target: &Expr, span: Span) -> Result<()> {
    match target.kind {
        ExprKind::Name(_) | ExprKind::Property { .. } | ExprKind::Index { .. } => Ok(()),
        _ => Err(Diagnostic::invalid("cannot assign to this", span)
            .with_help("expected a variable, property or index")),
    }
}
