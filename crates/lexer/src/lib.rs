//! Splits Groovy source into tokens.

mod text;
mod token;

use rustgroovy_diagnostics::{Diagnostic, Span};

pub use token::{Keyword, Symbol, Token, TokenKind};

/// Splits `source` into tokens. The last one is always [`TokenKind::End`].
pub fn lex(source: &str) -> Result<Vec<Token>> {
    lex_from(source, 0)
}

/// Splits the part of `source` that starts at the byte `start`.
pub fn lex_from(source: &str, start: usize) -> Result<Vec<Token>> {
    let mut lexer = Lexer {
        source,
        at: start,
        tokens: Vec::new(),
        newline: false,
        nesting: Vec::new(),
    };
    lexer.run()?;
    let end = lexer.at;
    lexer.push(TokenKind::End, end);
    Ok(lexer.tokens)
}

type Result<T> = std::result::Result<T, Diagnostic>;

/// An open bracket.
#[derive(Clone, Copy, PartialEq)]
enum Nesting {
    /// `(`, `[` or `?[`, inside which line breaks have no meaning.
    Group,
    /// `{`
    Brace,
    /// `${` in a string with these quotes. Its `}` continues the string.
    Embedded(Quote),
}

#[derive(Clone, Copy, PartialEq)]
enum Quote {
    Single,
    Double,
    TripleSingle,
    TripleDouble,
    Slashy,
    DollarSlashy,
}

impl Quote {
    fn close(self) -> &'static str {
        match self {
            Self::Single => "'",
            Self::Double => "\"",
            Self::TripleSingle => "'''",
            Self::TripleDouble => "\"\"\"",
            Self::Slashy => "/",
            Self::DollarSlashy => "/$",
        }
    }

    fn embeds(self) -> bool {
        !matches!(self, Self::Single | Self::TripleSingle)
    }
}

struct Lexer<'a> {
    source: &'a str,
    at: usize,
    tokens: Vec<Token>,
    /// Whether a meaningful line break was seen since the last token.
    newline: bool,
    nesting: Vec<Nesting>,
}

impl Lexer<'_> {
    fn rest(&self) -> &str {
        &self.source[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn eat(&mut self, text: &str) -> bool {
        let found = self.rest().starts_with(text);
        if found {
            self.at += text.len();
        }
        found
    }

    fn take_while(&mut self, accept: impl Fn(char) -> bool) -> &str {
        let start = self.at;
        let rest = self.rest();
        self.at += rest.find(|c| !accept(c)).unwrap_or(rest.len());
        &self.source[start..self.at]
    }

    fn span_from(&self, start: usize) -> Span {
        Span::new(start as u32, self.at as u32)
    }

    fn push(&mut self, kind: TokenKind, start: usize) {
        self.tokens.push(Token {
            kind,
            span: self.span_from(start),
            newline_before: std::mem::take(&mut self.newline),
        });
    }

    fn run(&mut self) -> Result<()> {
        if self.rest().starts_with("#!") {
            self.take_while(|c| c != '\n');
        }
        loop {
            self.skip_blanks()?;
            let Some(c) = self.peek() else { return Ok(()) };
            let start = self.at;
            if c.is_ascii_digit() || (c == '.' && self.digit_follows(1)) {
                self.number()?;
            } else if self.eat("$/") {
                self.string(Quote::DollarSlashy, start, true)?;
            } else if is_name_start(c) {
                self.word();
            } else if c == '\'' || c == '"' {
                self.quoted(start)?;
            } else if c == '/' && self.slashy_allowed() && self.slashy_closes() {
                self.at += 1;
                self.string(Quote::Slashy, start, true)?;
            } else {
                self.symbol(c, start)?;
            }
        }
    }

    fn digit_follows(&self, offset: usize) -> bool {
        self.rest()
            .as_bytes()
            .get(offset)
            .is_some_and(u8::is_ascii_digit)
    }

    fn skip_blanks(&mut self) -> Result<()> {
        loop {
            let rest = self.rest();
            if rest.starts_with([' ', '\t']) {
                self.at += 1;
            } else if rest.starts_with(['\n', '\r']) {
                self.at += 1;
                self.newline |= self.nesting.last() != Some(&Nesting::Group);
            } else if rest.starts_with("\\\n") {
                self.at += 2;
            } else if rest.starts_with("\\\r\n") {
                self.at += 3;
            } else if rest.starts_with("//") {
                self.take_while(|c| c != '\n' && c != '\r');
            } else if let Some(comment) = rest.strip_prefix("/*") {
                let Some(length) = comment.find("*/") else {
                    let span = Span::new(self.at as u32, self.at as u32 + 2);
                    return Err(Diagnostic::invalid("unclosed comment", span));
                };
                self.at += length + 4;
            } else {
                return Ok(());
            }
        }
    }

    fn word(&mut self) {
        let start = self.at;
        let word = self.take_while(is_name_part).to_owned();
        let keyword = Keyword::ALL.iter().copied().find(|k| k.text() == word);
        // After a dot every word is a name, except those that form `a.new B()`,
        // `A.this` and `A.super`.
        let kind = match keyword {
            Some(Keyword::New | Keyword::This | Keyword::Super) | None => keyword,
            Some(_) if self.after_member_selector() => None,
            Some(_) => keyword,
        };
        self.push(
            kind.map_or(TokenKind::Name(word), TokenKind::Keyword),
            start,
        );
    }

    fn after_member_selector(&self) -> bool {
        matches!(
            self.tokens.last().map(|t| &t.kind),
            Some(TokenKind::Symbol(
                Symbol::Dot
                    | Symbol::SafeDot
                    | Symbol::SpreadDot
                    | Symbol::SafeChainDot
                    | Symbol::MethodPointer
                    | Symbol::MethodReference
            ))
        )
    }

    fn number(&mut self) -> Result<()> {
        let start = self.at;
        let prefix = self.rest().get(..2).unwrap_or("").to_ascii_lowercase();
        let radix = match prefix.as_str() {
            "0x" => 16,
            "0b" => 2,
            _ => 10,
        };
        if radix != 10 {
            self.at += 2;
            let digits = self.digits(radix);
            if radix == 16 && self.rest().starts_with(['.', 'p', 'P']) && !self.range_follows() {
                let span = self.span_from(start);
                return Err(Diagnostic::unsupported(
                    "hexadecimal floating-point numbers",
                    span,
                ));
            }
            return self.integer(digits, radix, start);
        }

        let mut text = self.digits(10);
        let mut is_decimal = false;
        if self.rest().starts_with('.') && self.digit_follows(1) {
            self.at += 1;
            text.push('.');
            text += &self.digits(10);
            is_decimal = true;
        }
        if self.rest().starts_with(['e', 'E']) {
            let sign = usize::from(self.rest()[1..].starts_with(['+', '-']));
            if self.digit_follows(1 + sign) {
                text.push_str(&self.source[self.at..=self.at + sign]);
                self.at += 1 + sign;
                text += &self.digits(10);
                is_decimal = true;
            }
        }
        let float_suffix = self.rest().starts_with(['f', 'F', 'd', 'D']);
        if !is_decimal && !float_suffix {
            let octal = text.len() > 1 && text.starts_with('0');
            return self.integer(text, if octal { 8 } else { 10 }, start);
        }
        let suffix = self.suffix("FDG");
        self.end_number(&text, start)?;
        self.push(TokenKind::Decimal { text, suffix }, start);
        Ok(())
    }

    /// Whether the next `.` starts a range instead of a fraction.
    fn range_follows(&self) -> bool {
        let next = self.rest().as_bytes().get(1);
        next.is_none_or(|b| *b == b'.' || b.is_ascii_alphabetic())
            && self.rest().starts_with('.')
            && !next.is_some_and(u8::is_ascii_hexdigit)
    }

    /// Takes digits and underscores, and returns the digits. A last underscore
    /// stays behind, so that `end_number` rejects it.
    fn digits(&mut self, radix: u32) -> String {
        let taken = self
            .take_while(|c| c.is_digit(radix) || c == '_')
            .to_owned();
        let trimmed = taken.trim_end_matches('_');
        self.at -= taken.len() - trimmed.len();
        trimmed.replace('_', "")
    }

    fn suffix(&mut self, allowed: &str) -> Option<char> {
        let suffix = self.peek()?.to_ascii_uppercase();
        allowed.contains(suffix).then(|| {
            self.at += 1;
            suffix
        })
    }

    fn integer(&mut self, digits: String, radix: u32, start: usize) -> Result<()> {
        let suffix = self.suffix("ILG");
        self.end_number(&digits, start)?;
        if !digits.chars().all(|c| c.is_digit(radix)) {
            let span = self.span_from(start);
            return Err(Diagnostic::invalid("invalid octal number", span));
        }
        self.push(
            TokenKind::Integer {
                digits,
                radix,
                suffix,
            },
            start,
        );
        Ok(())
    }

    fn end_number(&mut self, digits: &str, start: usize) -> Result<()> {
        if digits.is_empty() || self.peek().is_some_and(is_name_part) {
            self.take_while(is_name_part);
            let span = self.span_from(start);
            return Err(Diagnostic::invalid("invalid number", span));
        }
        Ok(())
    }

    /// Whether a `/` here can start a string instead of dividing. It cannot
    /// right after a value, unless a line break comes in between.
    fn slashy_allowed(&self) -> bool {
        self.newline || !self.after_value()
    }

    fn after_value(&self) -> bool {
        match self.tokens.last().map(|t| &t.kind) {
            None => false,
            Some(TokenKind::Keyword(k)) => !matches!(
                k,
                Keyword::Assert
                    | Keyword::Case
                    | Keyword::Do
                    | Keyword::Else
                    | Keyword::In
                    | Keyword::Return
                    | Keyword::Throw
            ),
            Some(TokenKind::Symbol(s)) => matches!(
                s,
                Symbol::ParenClose
                    | Symbol::BracketClose
                    | Symbol::BraceClose
                    | Symbol::Increment
                    | Symbol::Decrement
            ),
            Some(_) => true,
        }
    }

    /// Whether the string that starts at this `/` has an end. After a value,
    /// `/` on a new line falls back to division if it does not.
    fn slashy_closes(&self) -> bool {
        if !self.after_value() {
            return true;
        }
        let mut previous = '/';
        self.rest()[1..].chars().any(|c| {
            let closes = c == '/' && previous != '\\';
            previous = c;
            closes
        })
    }

    fn symbol(&mut self, c: char, start: usize) -> Result<()> {
        if let Some(keyword) = self.negated_keyword() {
            self.at += 1;
            self.push(TokenKind::Symbol(Symbol::Not), start);
            let start = self.at;
            self.at += keyword.text().len();
            self.push(TokenKind::Keyword(keyword), start);
            return Ok(());
        }
        let found = Symbol::ALL
            .iter()
            .copied()
            .find(|symbol| self.rest().starts_with(symbol.text()));
        let Some(symbol) = found else {
            self.at += c.len_utf8();
            let span = self.span_from(start);
            return Err(Diagnostic::invalid(
                format!("unexpected character {c:?}"),
                span,
            ));
        };
        self.at += symbol.text().len();

        match symbol {
            Symbol::ParenOpen | Symbol::BracketOpen | Symbol::SafeIndex => {
                self.push(TokenKind::Symbol(symbol), start);
                self.nesting.push(Nesting::Group);
            }
            Symbol::BraceOpen => {
                self.push(TokenKind::Symbol(symbol), start);
                self.nesting.push(Nesting::Brace);
            }
            Symbol::ParenClose | Symbol::BracketClose | Symbol::BraceClose => {
                let closed = self.nesting.pop();
                self.push(TokenKind::Symbol(symbol), start);
                if let Some(Nesting::Embedded(quote)) = closed {
                    let start = self.at;
                    self.string(quote, start, false)?;
                }
            }
            _ => self.push(TokenKind::Symbol(symbol), start),
        }
        Ok(())
    }

    /// Recognizes `!in` and `!instanceof`, which are one operator each. They
    /// arrive as `!` directly followed by the keyword.
    fn negated_keyword(&self) -> Option<Keyword> {
        let rest = self.rest().strip_prefix('!')?;
        let (keyword, followers) = if rest.starts_with("instanceof") {
            (Keyword::Instanceof, &[' ', '\t', '\r', '\n'][..])
        } else {
            (Keyword::In, &[' ', '\t', '\r', '\n', '[', '(', '{'][..])
        };
        rest.strip_prefix(keyword.text())?
            .starts_with(followers)
            .then_some(keyword)
    }
}

pub(crate) fn is_name_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == '$'
}

pub(crate) fn is_name_part(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes tokens compactly: strings quoted, `¶` for a line break.
    fn show(source: &str) -> String {
        let tokens = match lex(source) {
            Ok(tokens) => tokens,
            Err(error) => return format!("ERROR@{}", error.span().start),
        };
        let mut out = Vec::new();
        for token in &tokens {
            let text = match &token.kind {
                TokenKind::Name(name) => name.clone(),
                TokenKind::Keyword(k) => k.text().to_uppercase(),
                TokenKind::Symbol(s) => s.text().to_owned(),
                TokenKind::Integer {
                    digits,
                    radix,
                    suffix,
                } => format!("{digits}r{radix}{}", suffix.map_or("".into(), String::from)),
                TokenKind::Decimal { text, suffix } => {
                    format!("{text}{}", suffix.map_or("".into(), String::from))
                }
                TokenKind::String(s) => format!("{s:?}"),
                TokenKind::GStringStart(s) => format!("<{s:?}"),
                TokenKind::GStringMiddle(s) => format!("|{s:?}"),
                TokenKind::GStringEnd(s) => format!("{s:?}>"),
                TokenKind::End => continue,
            };
            out.push(if token.newline_before {
                format!("¶{text}")
            } else {
                text
            });
        }
        out.join(" ")
    }

    #[test]
    fn line_breaks_count_outside_parentheses_only() {
        assert_eq!(show("a\nb"), "a ¶b");
        assert_eq!(show("(a\nb)"), "( a b )");
        assert_eq!(show("({a\nb})"), "( { a ¶b } )");
        assert_eq!(show("a \\\n b"), "a b");
        assert_eq!(show("a // c\nb /* x\n */ c"), "a ¶b c");
    }

    #[test]
    fn slash_divides_after_a_value() {
        assert_eq!(show("a / b / c"), "a / b / c");
        assert_eq!(show("(a) / b"), "( a ) / b");
        assert_eq!(show("x = /a b/"), "x = \"a b\"");
        assert_eq!(show(r"f(/\d\/\\w/)"), r#"f ( "\\d/\\\\w" )"#);
        assert_eq!(show("a\n/ b"), "a ¶/ b");
        assert_eq!(show("return /a/"), "RETURN \"a\"");
        assert_eq!(show("o.return / 2"), "o . return / 2r10");
    }

    #[test]
    fn numbers() {
        assert_eq!(show("1 1L 1g 1_000"), "1r10 1r10L 1r10G 1000r10");
        assert_eq!(show("0x1F 0b101 017 0"), "1Fr16 101r2 017r8 0r10");
        assert_eq!(show("1.5 .5 1e3 1E-3f 1d 1.0G"), "1.5 .5 1e3 1E-3F 1D 1.0G");
        assert_eq!(show("1..3 1.abs()"), "1r10 .. 3r10 1r10 . abs ( )");
        assert_eq!(show("0x1..0x3"), "1r16 .. 3r16");
        for bad in ["1_", "08", "1x", "0x", "0b2"] {
            assert_eq!(show(bad), "ERROR@0", "{bad}");
        }
    }

    #[test]
    fn string_escapes() {
        assert_eq!(show(r"'a\tb\'\u0041\101\$'"), "\"a\\tb'AA$\"");
        assert_eq!(show(r"'\uD83D\uDE00'"), "\"😀\"");
        assert_eq!(show("'''a\n'b'\\\nc'''"), "\"a\\n'b'c\"");
        assert_eq!(show("/a\\\nb/"), "\"ab\"");
        assert_eq!(show("'a\nb'"), "ERROR@0");
        assert_eq!(show(r"'\uu0041'"), "ERROR@1");
        assert_eq!(show(r"'\q'"), "ERROR@1");
        assert_eq!(show("$/a $$b $/ \\n/$"), "\"a $b / \\\\n\"");
    }

    #[test]
    fn embedded_expressions() {
        assert_eq!(show(r#""a${b}c""#), r#"<"a" { b } "c">"#);
        assert_eq!(show(r#""$a.b.c.""#), r#"<"" a . b . c ".">"#);
        assert_eq!(show(r#""$a$b""#), r#"<"" a |"" b "">"#);
        assert_eq!(
            show(r#""${"${x}"}""#),
            r#"<"" { <"" { x } "" > } "">"#.replace("\" >", "\">")
        );
        assert_eq!(show(r#""\$a""#), r#""$a""#);
        assert_eq!(show("/a$b $/"), "<\"a\" b \" $\">");
        assert_eq!(show("\"$ a\""), "ERROR@1");
    }

    #[test]
    fn negated_keywords() {
        assert_eq!(show("a !in b"), "a ! IN b");
        assert_eq!(show("!inside"), "! inside");
    }
}
