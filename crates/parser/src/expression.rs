use rustgroovy_ast::{Access, BinaryOp, Expr, ExprKind, Literal, MapEntry, TypeRef, UnaryOp};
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
    /// `as` and `instanceof`
    pub const TYPE: u8 = 12;
    pub const SHIFT: u8 = 13;
    pub const SUM: u8 = 14;
    pub const PRODUCT: u8 = 15;
    pub const SIGN: u8 = 16;
    pub const POWER: u8 = 17;
    pub const NOT: u8 = 18;
}

#[derive(Clone, Copy)]
enum Infix {
    Binary(BinaryOp),
    And,
    Or,
    Assign(Option<BinaryOp>),
    ElvisAssign,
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

/// The arguments of a call.
#[derive(Default)]
struct Arguments {
    named: Vec<MapEntry>,
    /// Where the named arguments are.
    span: Option<Span>,
    others: Vec<Expr>,
}

impl Arguments {
    fn finish(self) -> Vec<Expr> {
        let mut args = self.others;
        if let Some(span) = self.span {
            let kind = ExprKind::Map(self.named);
            args.insert(0, Expr { kind, span });
        }
        args
    }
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

        let is_call = matches!(
            expr.kind,
            ExprKind::Call { .. } | ExprKind::Computed { args: Some(_), .. }
        );
        // `(name) 1` is not a call, but `(a).name 1` is.
        let ends_with_name = !matches!(
            self.tokens[self.at - 1].kind,
            TokenKind::Symbol(Symbol::ParenClose)
        );
        let mut call = match expr.kind {
            ExprKind::Name(name) if self.at == first + 1 => ExprKind::Call {
                target: None,
                name,
                args: Vec::new(),
                access: Access::Plain,
            },
            ExprKind::Property {
                object,
                name,
                access,
            } if ends_with_name => ExprKind::Call {
                target: Some(object),
                name,
                args: Vec::new(),
                access,
            },
            ExprKind::Computed { .. } if ends_with_name && !is_call => expr.kind,
            _ if is_call => return self.unsupported("chains of calls without parentheses"),
            _ => return self.unsupported("calling the result of an expression"),
        };
        let mut args = Arguments::default();
        loop {
            self.argument(&mut args)?;
            if !self.eat(Symbol::Comma) {
                break;
            }
        }
        if self.argument_starts() {
            return self.unsupported("chains of calls without parentheses");
        }
        match &mut call {
            ExprKind::Call { args: all, .. } => *all = args.finish(),
            ExprKind::Computed { args: all, .. } => *all = Some(args.finish()),
            _ => unreachable!("only calls and computed names get here"),
        }
        Ok(Expr {
            kind: call,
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
                matches!(k, False | New | Null | Super | Switch | This | True)
                    || self.at_primitive(0)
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
            Infix::Assign(_) | Infix::ElvisAssign => {
                if matches!(&left.kind, ExprKind::Call { name, .. } if name == "var") {
                    return Err(Diagnostic::unsupported("multiple assignment", left_span));
                }
                check_target(&left, left_span)?;
                if self.is_parenthesized(&left) {
                    // `(a) = b` assigns the first element of `b`.
                    return Err(Diagnostic::unsupported("multiple assignment", left_span));
                }
                let value = Box::new(self.statement_expression()?);
                match infix {
                    Infix::Assign(op) => ExprKind::Assign {
                        op,
                        target: left,
                        value,
                    },
                    _ => ExprKind::ElvisAssign(left, value),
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
            ExprKind::Property { .. }
            | ExprKind::Computed { .. }
            | ExprKind::Index { .. }
            | ExprKind::Assign { .. }
            | ExprKind::ElvisAssign(..) => text.starts_with('(') && text.ends_with(')'),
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
            TokenKind::Keyword(Keyword::As) => return one(Infix::As, level::TYPE),
            TokenKind::Keyword(Keyword::Instanceof) => {
                return one(Infix::InstanceOf { negated: false }, level::TYPE);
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
                Some((Infix::InstanceOf { negated: true }, level::TYPE, 2))
            }
            Symbol::Equal => one(Binary(Op::Equal), level::EQUALITY),
            Symbol::NotEqual => one(Binary(Op::NotEqual), level::EQUALITY),
            Symbol::Spaceship => one(Binary(Op::Compare), level::EQUALITY),
            Symbol::Identical | Symbol::NotIdentical => {
                one(Unsupported("`===` and `!==`"), level::EQUALITY)
            }
            Symbol::RegexFind => one(Binary(Op::Find), level::REGEX),
            Symbol::RegexMatch => one(Binary(Op::Match), level::REGEX),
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
            Symbol::ElvisAssign => one(Infix::ElvisAssign, level::ASSIGN),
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
            Symbol::BitNot => self.unary(UnaryOp::BitNot, level::NOT)?,
            Symbol::Plus => self.unary(UnaryOp::Plus, level::SIGN)?,
            Symbol::Minus => match self.negative_number()? {
                Some(literal) => ExprKind::Literal(literal),
                None if self.follows_name_in_parentheses() => {
                    self.unary(UnaryOp::Minus, level::NOT)?
                }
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
                return self.unsupported(
                    "`(x & y)` or `(x.y)` before a value, which Groovy takes for a cast",
                );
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

    /// Whether `(x) +` or `(x) -` is in front of this `-`. Groovy starts to read
    /// that as a cast, and the `-` then binds more tightly than `**`.
    fn follows_name_in_parentheses(&self) -> bool {
        let mut before = self.tokens[..self.at].iter().rev().map(|token| &token.kind);
        if !matches!(
            before.next(),
            Some(TokenKind::Symbol(Symbol::Plus | Symbol::Minus))
        ) || before.next() != Some(&TokenKind::Symbol(Symbol::ParenClose))
        {
            return false;
        }
        loop {
            if !matches!(before.next(), Some(TokenKind::Name(_))) {
                return false;
            }
            match before.next() {
                Some(TokenKind::Symbol(Symbol::Dot)) => {}
                Some(TokenKind::Symbol(Symbol::ParenOpen)) => break,
                _ => return false,
            }
        }
        // `f(x) + -y` is a call.
        !matches!(
            before.next(),
            Some(
                TokenKind::Name(_)
                    | TokenKind::Symbol(
                        Symbol::ParenClose | Symbol::BracketClose | Symbol::BraceClose
                    )
            )
        )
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

    /// Whether this is `(x & y)` or `(x.y)` in front of a value. Groovy reads it
    /// as a cast, but takes `(x.y) + 1` for a sum.
    fn casts_to_intersection(&self) -> bool {
        let mut length = 0;
        let mut types = 0;
        loop {
            length += 1;
            while self.is_symbol_ahead(1 + length, Symbol::Dot) {
                length += 2;
            }
            if self.name_ahead(length).is_none() {
                return false;
            }
            types += 1;
            length += 1;
            if !self.is_symbol_ahead(length, Symbol::BitAnd) {
                break;
            }
        }
        let next = length + 1;
        let is_cast = if types > 1 {
            self.is_keyword_ahead(next, Keyword::As)
                || self.is_keyword_ahead(next, Keyword::In)
                || self.castable(next)
        } else {
            self.castable(next)
                && !self.is_symbol_ahead(next, Symbol::Plus)
                && !self.is_symbol_ahead(next, Symbol::Minus)
                && !self.cast_starts()
        };
        length > 2 && self.is_symbol_ahead(length, Symbol::ParenClose) && is_cast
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
        let end = self.after_dimensions(length + 1);
        self.is_symbol_ahead(end, Symbol::ParenClose) && self.castable(end + 1)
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
                Symbol::Dot | Symbol::SafeDot | Symbol::SpreadDot => {
                    self.advance();
                    let access = match symbol {
                        Symbol::Dot => Access::Plain,
                        Symbol::SafeDot => Access::Safe,
                        _ => Access::Spread,
                    };
                    self.member(expr, access)?
                }
                Symbol::BracketOpen
                    if same_line
                        && self.is_symbol_ahead(1, Symbol::BracketClose)
                        && let Some(name) = dotted_name(&expr).filter(|name| is_type(name)) =>
                {
                    self.advance();
                    self.advance();
                    ExprKind::Name(name + "[]")
                }
                Symbol::BracketOpen | Symbol::SafeIndex if same_line => {
                    self.advance();
                    self.index(expr, symbol == Symbol::SafeIndex)?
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
                    ExprKind::Name(_) | ExprKind::Property { .. }
                        if self.is_parenthesized(&expr) =>
                    {
                        let feature = "calling a name in parentheses";
                        return Err(Diagnostic::unsupported(feature, expr.span));
                    }
                    ExprKind::Name(name) => ExprKind::Call {
                        target: None,
                        name,
                        args: self.arguments()?,
                        access: Access::Plain,
                    },
                    // `'name'()` calls the method with this name.
                    ExprKind::Literal(Literal::String(name)) => ExprKind::Call {
                        target: None,
                        name,
                        args: self.arguments()?,
                        access: Access::Plain,
                    },
                    ExprKind::GString { .. } => {
                        if self.source[expr.span.start as usize..].starts_with('(') {
                            let feature = "calling a name in parentheses";
                            return Err(Diagnostic::unsupported(feature, expr.span));
                        }
                        ExprKind::Computed {
                            target: None,
                            name: Box::new(expr),
                            args: Some(self.arguments()?),
                            access: Access::Plain,
                        }
                    }
                    _ => ExprKind::CallValue {
                        callee: Box::new(expr),
                        args: self.arguments()?,
                    },
                },
                // A closure on the next line still belongs to this expression.
                Symbol::BraceOpen => self.trailing_closure(expr)?,
                Symbol::SafeChainDot => return self.unsupported("`??.`"),
                Symbol::MethodPointer | Symbol::MethodReference => {
                    self.advance();
                    let name = match self.token().kind.clone() {
                        TokenKind::Name(name) | TokenKind::String(name) => name,
                        TokenKind::Keyword(Keyword::New) => {
                            return self.unsupported("creating objects");
                        }
                        _ => return self.unsupported("computed member names"),
                    };
                    self.advance();
                    ExprKind::MethodPointer(Box::new(expr), name)
                }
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

    /// Adds a closure in braces to the call before it.
    fn trailing_closure(&mut self, expr: Expr) -> Result<ExprKind> {
        let first = (0..self.at).rfind(|&at| self.tokens[at].span.start == expr.span.start);
        let parenthesized = first.is_some_and(|first| {
            self.tokens[first].kind == TokenKind::Symbol(Symbol::ParenOpen)
                && self.closing_from(first) == Some(self.at - 1)
        });
        let start = self.span();
        let closure = self.closure()?;
        let closure = Expr {
            kind: ExprKind::Closure(closure),
            span: self.span_since(start),
        };
        Ok(match expr.kind {
            _ if parenthesized => {
                let feature = "a closure after parentheses";
                return Err(Diagnostic::unsupported(feature, closure.span));
            }
            ExprKind::Name(name) => ExprKind::Call {
                target: None,
                name,
                args: vec![closure],
                access: Access::Plain,
            },
            ExprKind::Property {
                object,
                name,
                access,
            } => ExprKind::Call {
                target: Some(object),
                name,
                args: vec![closure],
                access,
            },
            ExprKind::Call {
                target,
                name,
                mut args,
                access,
            } => {
                args.push(closure);
                ExprKind::Call {
                    target,
                    name,
                    args,
                    access,
                }
            }
            ExprKind::GString { .. } => ExprKind::Computed {
                target: None,
                name: Box::new(expr),
                args: Some(vec![closure]),
                access: Access::Plain,
            },
            ExprKind::Computed {
                target,
                name,
                args,
                access,
            } => {
                let mut args = args.unwrap_or_default();
                args.push(closure);
                ExprKind::Computed {
                    target,
                    name,
                    args: Some(args),
                    access,
                }
            }
            ExprKind::CallValue { callee, mut args } => {
                args.push(closure);
                ExprKind::CallValue { callee, args }
            }
            _ => ExprKind::CallValue {
                callee: Box::new(expr),
                args: vec![closure],
            },
        })
    }

    fn member(&mut self, object: Expr, access: Access) -> Result<ExprKind> {
        let object = Box::new(object);
        let name = match self.token().kind.clone() {
            TokenKind::Name(name) | TokenKind::String(name) => name,
            TokenKind::GStringStart(_) | TokenKind::Symbol(Symbol::ParenOpen) => {
                let name = Box::new(self.computed_name()?);
                let is_call = self.is_symbol(Symbol::ParenOpen) && !self.token().newline_before;
                return Ok(ExprKind::Computed {
                    target: Some(object),
                    name,
                    args: is_call.then(|| self.arguments()).transpose()?,
                    access,
                });
            }
            TokenKind::Symbol(Symbol::At) => {
                self.advance();
                if matches!(self.token().kind, TokenKind::GStringStart(_)) {
                    return self.unsupported("computed member names after `.@`");
                }
                let (name, _) = self.expect_name()?;
                return Ok(ExprKind::Attribute {
                    object,
                    name,
                    access,
                });
            }
            TokenKind::Symbol(Symbol::Less) => return self.unsupported("generic types"),
            TokenKind::Symbol(Symbol::BraceOpen) => {
                return self.unsupported("a closure as a member");
            }
            TokenKind::Keyword(Keyword::This) if access == Access::Plain => {
                self.advance();
                let span = object.span;
                return match dotted_name(&object) {
                    Some(name) => Ok(ExprKind::OuterThis(TypeRef { name, span })),
                    None => Err(Diagnostic::invalid("expected a class", span)),
                };
            }
            TokenKind::Keyword(Keyword::New | Keyword::This | Keyword::Super) => {
                return self.unsupported("this kind of member");
            }
            TokenKind::Keyword(keyword) => keyword.text().to_owned(),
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
                access,
            });
        }
        Ok(ExprKind::Property {
            object,
            name,
            access,
        })
    }

    /// `"$name"` or `(name)` after a dot.
    fn computed_name(&mut self) -> Result<Expr> {
        let token = self.token().clone();
        self.advance();
        if let TokenKind::GStringStart(text) = token.kind {
            return self.gstring(text, token.span);
        }
        let name = self.expression()?;
        self.expect(Symbol::ParenClose)?;
        Ok(name)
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

    fn index(&mut self, object: Expr, safe: bool) -> Result<ExprKind> {
        if self.is_symbol(Symbol::BracketClose) || self.is_symbol(Symbol::Colon) {
            return self.unsupported("empty brackets after a value");
        }
        let start = self.span();
        let mut index = self.list_items()?;
        let is_single = index.len() == 1 && !matches!(index[0].kind, ExprKind::Spread(_));
        let index = match index.pop() {
            Some(only) if is_single => only,
            last => {
                index.extend(last);
                Expr {
                    kind: ExprKind::List(index),
                    span: self.span_since(start),
                }
            }
        };
        self.expect(Symbol::BracketClose)?;
        Ok(ExprKind::Index {
            object: Box::new(object),
            index: Box::new(index),
            safe,
        })
    }

    /// Parses values up to a `]`, separated by commas.
    fn list_items(&mut self) -> Result<Vec<Expr>> {
        let mut items = Vec::new();
        loop {
            let start = self.span();
            let spread = self.eat(Symbol::Star);
            let item = self.expression()?;
            if self.is_symbol(Symbol::Colon) {
                return self.unsupported("`:` at this place in brackets");
            }
            items.push(if spread {
                Expr {
                    kind: ExprKind::Spread(Box::new(item)),
                    span: self.span_since(start),
                }
            } else {
                item
            });
            if !self.eat(Symbol::Comma) || self.is_symbol(Symbol::BracketClose) {
                return Ok(items);
            }
        }
    }

    /// Parses a list or map literal after its `[`.
    fn list_or_map(&mut self) -> Result<ExprKind> {
        // `[:]` and `[,]` are empty.
        for (symbol, empty) in [
            (Symbol::Colon, ExprKind::Map(Vec::new())),
            (Symbol::Comma, ExprKind::List(Vec::new())),
        ] {
            if self.is_symbol(symbol) && self.is_symbol_ahead(1, Symbol::BracketClose) {
                self.advance();
                self.advance();
                return Ok(empty);
            }
        }
        if self.eat(Symbol::BracketClose) {
            return Ok(ExprKind::List(Vec::new()));
        }
        let kind = if self.map_entry_starts() {
            let mut entries = Vec::new();
            loop {
                if !self.map_entry_starts() {
                    return Err(self.unexpected().with_help("expected `key: value`"));
                }
                entries.push(self.map_entry()?);
                if !self.eat(Symbol::Comma) || self.is_symbol(Symbol::BracketClose) {
                    break;
                }
            }
            ExprKind::Map(entries)
        } else {
            ExprKind::List(self.list_items()?)
        };
        self.expect(Symbol::BracketClose)?;
        Ok(kind)
    }

    /// Whether `key:` or `*:` starts here.
    fn map_entry_starts(&self) -> bool {
        let end = match &self.token().kind {
            TokenKind::Symbol(Symbol::ParenOpen | Symbol::BracketOpen | Symbol::BraceOpen) => {
                self.closing(0)
            }
            TokenKind::GStringStart(_) => {
                let mut open = 0;
                (0..)
                    .find_map(|at| {
                        match self.ahead(at).kind {
                            TokenKind::GStringStart(_) => open += 1,
                            TokenKind::GStringEnd(_) => open -= 1,
                            TokenKind::End => return Some(None),
                            _ => {}
                        }
                        (open == 0).then_some(Some(at))
                    })
                    .flatten()
            }
            TokenKind::End => None,
            _ => Some(0),
        };
        end.is_some_and(|end| self.is_symbol_ahead(end + 1, Symbol::Colon))
    }

    fn map_entry(&mut self) -> Result<MapEntry> {
        if self.eat(Symbol::Star) {
            self.expect(Symbol::Colon)?;
            return Ok(MapEntry::Spread(self.expression()?));
        }
        let span = self.span();
        let name = match &self.token().kind {
            TokenKind::Name(name) => Some(name.clone()),
            TokenKind::Keyword(keyword) => Some(keyword.text().to_owned()),
            _ => None,
        };
        let key = match name {
            Some(name) => {
                self.advance();
                Expr {
                    kind: ExprKind::Literal(Literal::String(name)),
                    span,
                }
            }
            None => self.primary()?,
        };
        self.expect(Symbol::Colon)?;
        Ok(MapEntry::Pair(key, self.expression()?))
    }

    pub(crate) fn arguments(&mut self) -> Result<Vec<Expr>> {
        self.expect(Symbol::ParenOpen)?;
        let mut args = Arguments::default();
        if self.eat(Symbol::ParenClose) {
            return Ok(args.finish());
        }
        loop {
            self.argument(&mut args)?;
            if self.eat(Symbol::ParenClose) {
                return Ok(args.finish());
            }
            self.expect(Symbol::Comma)?;
            // A last comma without an argument is fine.
            if self.eat(Symbol::ParenClose) {
                return Ok(args.finish());
            }
        }
    }

    fn argument(&mut self, args: &mut Arguments) -> Result<()> {
        let start = self.span();
        if self.map_entry_starts() {
            let entry = self.map_entry()?;
            args.named.push(entry);
            args.span = Some(args.span.unwrap_or(start).to(self.span_since(start)));
            return Ok(());
        }
        let spread = self.eat(Symbol::Star);
        let arg = self.expression()?;
        args.others.push(if spread {
            Expr {
                kind: ExprKind::Spread(Box::new(arg)),
                span: self.span_since(start),
            }
        } else {
            arg
        });
        Ok(())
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
            TokenKind::Name(_)
                if self.is_symbol_ahead(1, Symbol::Arrow) && self.at + 1 != self.case_arrow =>
            {
                let kind = ExprKind::Closure(self.lambda()?);
                let span = self.span_since(token.span);
                return Ok(Expr { kind, span });
            }
            TokenKind::Name(name) => {
                self.advance();
                self.use_name(&name);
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
                Keyword::New => {
                    let kind = self.creation()?;
                    let span = self.span_since(token.span);
                    return Ok(Expr { kind, span });
                }
                Keyword::This | Keyword::Super
                    if self.is_symbol_ahead(1, Symbol::ParenOpen)
                        && !self.ahead(1).newline_before =>
                {
                    self.advance();
                    let is_super = keyword == Keyword::Super;
                    let args = self.arguments()?;
                    let kind = ExprKind::CallConstructor { is_super, args };
                    let span = self.span_since(token.span);
                    return Ok(Expr { kind, span });
                }
                Keyword::This => {
                    self.advance();
                    return Ok(Expr {
                        kind: ExprKind::This,
                        span: token.span,
                    });
                }
                Keyword::Super => {
                    self.advance();
                    if !self.is_symbol(Symbol::Dot) {
                        return self.unsupported("`super` without a member");
                    }
                    return Ok(Expr {
                        kind: ExprKind::Super,
                        span: token.span,
                    });
                }
                Keyword::Switch => {
                    let (subject, cases) = self.switch(true)?;
                    let subject = Box::new(subject);
                    let kind = ExprKind::Switch { subject, cases };
                    let span = self.span_since(token.span);
                    return Ok(Expr { kind, span });
                }
                Keyword::As | Keyword::In => return self.unsupported("`as` and `in` as names"),
                _ if self.at_primitive(0) && self.after_dimensions(1) > 1 => {
                    let ty = self.type_ref()?;
                    return Ok(Expr {
                        kind: ExprKind::Name(ty.name),
                        span: ty.span,
                    });
                }
                _ if self.at_primitive(0) || keyword == Keyword::Void => {
                    return self.unsupported("primitive types as values");
                }
                _ => return Err(self.unexpected()),
            },
            TokenKind::Symbol(Symbol::ParenOpen) => return self.parenthesized(),
            TokenKind::Symbol(Symbol::BracketOpen) => {
                self.advance();
                let kind = self.list_or_map()?;
                let span = self.span_since(token.span);
                return Ok(Expr { kind, span });
            }
            TokenKind::Symbol(Symbol::BraceOpen) => {
                let kind = ExprKind::Closure(self.closure()?);
                let span = self.span_since(token.span);
                return Ok(Expr { kind, span });
            }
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
        if self.closing(0).is_some_and(|end| {
            self.is_symbol_ahead(end + 1, Symbol::Arrow) && self.at + end + 1 != self.case_arrow
        }) {
            let kind = ExprKind::Closure(self.lambda()?);
            let span = self.span_since(start);
            return Ok(Expr { kind, span });
        }
        self.advance();
        let inner = self.statement_expression()?;
        if self.is_symbol(Symbol::Comma) {
            return self.unsupported("multiple assignment at this place");
        }
        self.expect(Symbol::ParenClose)?;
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

/// The name that an expression such as `a.b.C` spells.
fn dotted_name(expr: &Expr) -> Option<String> {
    match &expr.kind {
        ExprKind::Name(name) => Some(name.clone()),
        ExprKind::Property {
            object,
            name,
            access: Access::Plain,
        } => Some(format!("{}.{name}", dotted_name(object)?)),
        _ => None,
    }
}

/// Whether the last part of a dotted name looks like a class.
fn is_type(name: &str) -> bool {
    let last = name.rsplit('.').next();
    last.is_some_and(|name| name.starts_with(char::is_uppercase))
}

/// Groovy also allows `++` on other values, which leaves them unchanged.
fn check_step(target: &Expr) -> Result<()> {
    check_target(target, target.span)
        .map_err(|error| Diagnostic::unsupported("`++` and `--` on this", error.span()))
}

fn check_target(target: &Expr, span: Span) -> Result<()> {
    match target.kind {
        ExprKind::Name(_)
        | ExprKind::Property { .. }
        | ExprKind::Index { .. }
        | ExprKind::Attribute { .. }
        | ExprKind::Computed { args: None, .. } => Ok(()),
        _ => Err(Diagnostic::invalid("cannot assign to this", span)
            .with_help("expected a variable, property or index")),
    }
}
