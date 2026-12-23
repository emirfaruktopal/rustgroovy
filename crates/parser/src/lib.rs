//! Builds the syntax tree.
//!
//! The parser stops at the first problem. Syntax that Groovy has but this
//! implementation does not is reported as unsupported, never as an error in
//! the script.

mod class;
mod expression;
mod literal;
mod statement;

use std::collections::BTreeSet;

use rustgroovy_ast::{Script, TypeRef};
use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_lexer::{Keyword, Symbol, Token, TokenKind, lex_from};

type Result<T> = std::result::Result<T, Diagnostic>;

/// How deeply the syntax tree may nest. Later stages walk the tree
/// recursively, so this also bounds how much stack they need.
const MAX_DEPTH: u32 = 1000;

/// The share of [`MAX_DEPTH`] that a recursive call of the parser uses up. It
/// needs far more stack than one more link in a chain like `a + b + c`.
const RECURSION: u32 = 5;

/// Parses a script.
///
/// Nested code is parsed recursively, up to a limit. Reaching it can take
/// about 4 MiB of stack in a debug build, so call this on a thread with at
/// least 8 MiB.
pub fn parse(source: &str) -> Result<Script> {
    parse_from(source, 0)
}

/// Parses the part of `source` that starts at the byte `start`. Positions still
/// count from the beginning.
pub fn parse_from(source: &str, start: usize) -> Result<Script> {
    // Like Groovy, report an unreadable token anywhere before a syntax error.
    let mut parser = Parser {
        source,
        tokens: lex_from(source, start)?,
        at: 0,
        depth: 0,
        names: vec![Names::default()],
        anonymous: vec![0],
        case_arrow: 0,
        compilation: Vec::new(),
    };
    parser.script()
}

struct Parser<'a> {
    source: &'a str,
    tokens: Vec<Token>,
    at: usize,
    depth: u32,
    /// The names in the code that is being parsed and in the code around it.
    names: Vec<Names>,
    /// How many anonymous classes each class around the code has so far.
    anonymous: Vec<usize>,
    /// The token `->` after the `case` that is being parsed, which starts no
    /// lambda.
    case_arrow: usize,
    /// See [`Script::compilation`].
    compilation: Vec<TypeRef>,
}

/// The names that a method or closure uses.
#[derive(Default)]
struct Names {
    used: BTreeSet<String>,
    /// Those in closures inside of it.
    captured: BTreeSet<String>,
    yields: Yields,
}

/// What `yield` means in the code that is being parsed.
#[derive(Default, Clone, Copy)]
enum Yields {
    /// A name like any other.
    #[default]
    Nothing,
    /// The value of a switch expression.
    Value,
    /// The value of a switch statement, if this is the depth of the nesting.
    Last(u32),
}

impl Parser<'_> {
    fn token(&self) -> &Token {
        self.ahead(0)
    }

    /// The token `offset` places ahead, or the end.
    fn ahead(&self, offset: usize) -> &Token {
        &self.tokens[(self.at + offset).min(self.tokens.len() - 1)]
    }

    fn span(&self) -> Span {
        self.token().span
    }

    /// From `start` to the last token taken.
    fn span_since(&self, start: Span) -> Span {
        if self.at == 0 {
            return start;
        }
        let end = self.tokens[self.at - 1].span.end;
        Span::new(start.start, end.max(start.start))
    }

    fn advance(&mut self) -> Token {
        let token = self.token().clone();
        if self.at < self.tokens.len() - 1 {
            self.at += 1;
        }
        token
    }

    fn is_symbol_ahead(&self, offset: usize, symbol: Symbol) -> bool {
        self.ahead(offset).kind == TokenKind::Symbol(symbol)
    }

    fn is_symbol(&self, symbol: Symbol) -> bool {
        self.is_symbol_ahead(0, symbol)
    }

    fn is_keyword_ahead(&self, offset: usize, keyword: Keyword) -> bool {
        self.ahead(offset).kind == TokenKind::Keyword(keyword)
    }

    fn is_keyword(&self, keyword: Keyword) -> bool {
        self.is_keyword_ahead(0, keyword)
    }

    fn name_ahead(&self, offset: usize) -> Option<&str> {
        match &self.ahead(offset).kind {
            TokenKind::Name(name) => Some(name),
            _ => None,
        }
    }

    fn eat(&mut self, symbol: Symbol) -> bool {
        let found = self.is_symbol(symbol);
        if found {
            self.advance();
        }
        found
    }

    fn eat_keyword(&mut self, keyword: Keyword) -> bool {
        let found = self.is_keyword(keyword);
        if found {
            self.advance();
        }
        found
    }

    fn expect(&mut self, symbol: Symbol) -> Result<()> {
        if self.eat(symbol) {
            return Ok(());
        }
        let expected = format!("expected `{}`", symbol.text());
        Err(self.unexpected().with_help(expected))
    }

    fn expect_name(&mut self) -> Result<(String, Span)> {
        let span = self.span();
        match self.name_ahead(0) {
            Some(name) => {
                let name = name.to_owned();
                self.advance();
                Ok((name, span))
            }
            None if self.is_keyword(Keyword::As) || self.is_keyword(Keyword::In) => {
                Err(Diagnostic::unsupported("`as` and `in` as names", span))
            }
            None => Err(self.unexpected().with_help("expected a name")),
        }
    }

    /// Remembers that the current method or closure uses a name.
    fn use_name(&mut self, name: &str) {
        if let Some(names) = self.names.last_mut()
            && !names.used.contains(name)
        {
            names.used.insert(name.to_owned());
        }
    }

    /// The error for a token that does not fit.
    fn unexpected(&self) -> Diagnostic {
        let token = self.token();
        if token.kind == TokenKind::End {
            return Diagnostic::invalid("unexpected end of input", token.span);
        }
        let text = &self.source[std::ops::Range::from(token.span)];
        Diagnostic::invalid(format!("unexpected `{text}`"), token.span)
    }

    fn unsupported<T>(&self, feature: &str) -> Result<T> {
        Err(Diagnostic::unsupported(feature, self.span()))
    }

    /// Counts more nesting until `depth` is restored.
    fn deepen(&mut self, amount: u32) -> Result<()> {
        self.depth += amount;
        if self.depth > MAX_DEPTH {
            return self.unsupported("code nested this deeply");
        }
        Ok(())
    }

    /// Whether a type starts here. This says nothing about what follows it.
    fn at_primitive(&self, offset: usize) -> bool {
        use Keyword::*;
        matches!(
            self.ahead(offset).kind,
            TokenKind::Keyword(Boolean | Byte | Char | Short | Int | Long | Float | Double)
        )
    }

    /// The number of tokens of the dotted name that starts here, or 0.
    pub(crate) fn qualified_name_length(&self) -> usize {
        if self.name_ahead(0).is_none() {
            return 0;
        }
        let mut length = 1;
        while self.is_symbol_ahead(length, Symbol::Dot) && self.name_ahead(length + 1).is_some() {
            length += 2;
        }
        length
    }

    /// If generic type arguments start at `offset`, such as `<String, ?>`, the
    /// offset after them.
    fn after_type_arguments(&self, offset: usize) -> Option<usize> {
        if !self.is_symbol_ahead(offset, Symbol::Less) {
            return None;
        }
        let mut open = 0;
        for at in offset.. {
            match &self.ahead(at).kind {
                TokenKind::Symbol(Symbol::Less) => open += 1,
                TokenKind::Symbol(Symbol::Greater) => {
                    open -= 1;
                    if open == 0 {
                        return Some(at + 1);
                    }
                }
                TokenKind::Name(_)
                | TokenKind::Keyword(Keyword::Extends | Keyword::Super)
                | TokenKind::Symbol(
                    Symbol::Dot
                    | Symbol::Comma
                    | Symbol::Question
                    | Symbol::BitAnd
                    | Symbol::BracketOpen
                    | Symbol::BracketClose,
                ) => {}
                _ if self.at_primitive(at) => {}
                _ => return None,
            }
        }
        None
    }

    /// The offset after the pairs of empty brackets that start at `offset`.
    fn after_dimensions(&self, mut offset: usize) -> usize {
        while self.is_symbol_ahead(offset, Symbol::BracketOpen)
            && self.is_symbol_ahead(offset + 1, Symbol::BracketClose)
        {
            offset += 2;
        }
        offset
    }

    fn type_ref(&mut self) -> Result<TypeRef> {
        let start = self.span();
        let mut name = if self.at_primitive(0) || self.is_keyword(Keyword::Void) {
            self.advance();
            self.source[std::ops::Range::from(start)].to_owned()
        } else {
            let mut name = self.expect_name()?.0;
            while self.is_symbol(Symbol::Dot) {
                self.advance();
                name.push('.');
                name += &self.expect_name()?.0;
            }
            // Without type arguments it is a comparison, as in `a as Long < b`.
            if self.is_symbol(Symbol::Less)
                && let Some(end) = self.after_type_arguments(0)
            {
                // Type arguments have no effect.
                for _ in 0..end {
                    self.advance();
                }
            }
            name
        };
        for _ in 0..self.after_dimensions(0) / 2 {
            self.advance();
            self.advance();
            name += "[]";
        }
        let span = self.span_since(start);
        Ok(TypeRef { name, span })
    }
}
