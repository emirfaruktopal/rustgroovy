//! String literals.

use rustgroovy_diagnostics::{Diagnostic, Span};

use crate::{Lexer, Nesting, Quote, Result, Symbol, TokenKind, is_name_part, is_name_start};

/// The text of a string while it is being read. Escapes can name single
/// UTF-16 units, so the units are only combined at the end.
#[derive(Default)]
struct Units(Vec<u16>);

impl Units {
    fn push(&mut self, c: char) {
        self.0.extend_from_slice(c.encode_utf16(&mut [0; 2]));
    }

    fn finish(self, span: Span) -> Result<String> {
        String::from_utf16(&self.0)
            .map_err(|_| Diagnostic::unsupported("strings with half a surrogate pair", span))
    }
}

impl Lexer<'_> {
    pub(crate) fn quoted(&mut self, start: usize) -> Result<()> {
        let quotes = [
            ("'''", Quote::TripleSingle),
            ("\"\"\"", Quote::TripleDouble),
            ("'", Quote::Single),
            ("\"", Quote::Double),
        ];
        for (open, quote) in quotes {
            if self.eat(open) {
                return self.string(quote, start, true);
            }
        }
        unreachable!("only called at a quote")
    }

    /// Reads a string up to its end or its next embedded expression. `first`
    /// is false after an embedded expression.
    pub(crate) fn string(&mut self, quote: Quote, start: usize, first: bool) -> Result<()> {
        let mut units = Units::default();
        loop {
            if self.at_close(quote) {
                self.at += quote.close().len();
                let text = units.finish(self.span_from(start))?;
                let kind = if first {
                    TokenKind::String(text)
                } else {
                    TokenKind::GStringEnd(text)
                };
                self.push(kind, start);
                return Ok(());
            }
            let Some(c) = self.peek() else {
                return Err(self.unclosed(quote, start));
            };
            match c {
                '$' if quote.embeds() && self.embedded_follows() => {
                    let text = units.finish(self.span_from(start))?;
                    let kind = if first {
                        TokenKind::GStringStart(text)
                    } else {
                        TokenKind::GStringMiddle(text)
                    };
                    self.push(kind, start);
                    return self.embedded(quote);
                }
                '$' if matches!(quote, Quote::Double | Quote::TripleDouble) => {
                    let span = Span::new(self.at as u32, self.at as u32 + 1);
                    return Err(
                        Diagnostic::invalid("`$` must be followed by a name or `{`", span)
                            .with_help("write `\\$` for a dollar sign"),
                    );
                }
                '$' if quote == Quote::DollarSlashy => self.dollar_escape(&mut units),
                '\\' => self.escape(quote, &mut units)?,
                '\n' | '\r' if matches!(quote, Quote::Single | Quote::Double) => {
                    return Err(self.unclosed(quote, start));
                }
                '\r' if self.rest().starts_with("\r\n") => self.at += 1,
                _ => {
                    units.push(c);
                    self.at += c.len_utf8();
                }
            }
        }
    }

    fn at_close(&self, quote: Quote) -> bool {
        let Some(rest) = self.rest().strip_prefix(quote.close()) else {
            return false;
        };
        match quote {
            // `''''` ends with a quote that belongs to the text.
            Quote::TripleSingle => !rest.starts_with('\''),
            Quote::TripleDouble => !rest.starts_with('"'),
            _ => true,
        }
    }

    fn unclosed(&self, quote: Quote, start: usize) -> Diagnostic {
        let length = quote.close().len().min(self.source.len() - start);
        let span = Span::new(start as u32, (start + length) as u32);
        // `\/` is an escaped slash, unless that leaves the string without an end.
        if quote == Quote::Slashy && self.source[start..].contains("\\/") {
            return Diagnostic::unsupported("slashy strings ending with a backslash", span);
        }
        Diagnostic::invalid("unclosed string", span)
    }

    fn embedded_follows(&self) -> bool {
        self.rest()[1..]
            .chars()
            .next()
            .is_some_and(|c| c == '{' || (is_name_start(c) && c != '$'))
    }

    fn embedded(&mut self, quote: Quote) -> Result<()> {
        self.at += 1;
        if self.rest().starts_with('{') {
            let start = self.at;
            self.at += 1;
            self.push(TokenKind::Symbol(Symbol::BraceOpen), start);
            self.nesting.push(Nesting::Embedded(quote));
            // The main loop continues and returns here at the closing brace.
            return Ok(());
        }
        loop {
            let start = self.at;
            let name = self.take_while(|c| is_name_part(c) && c != '$').to_owned();
            let kind = match name.as_str() {
                "this" => TokenKind::Keyword(crate::Keyword::This),
                "super" => TokenKind::Keyword(crate::Keyword::Super),
                _ => TokenKind::Name(name),
            };
            self.push(kind, start);
            let mut next = self.rest().chars();
            let continues = next.next() == Some('.')
                && next.next().is_some_and(|c| is_name_start(c) && c != '$');
            if !continues {
                break;
            }
            let start = self.at;
            self.at += 1;
            self.push(TokenKind::Symbol(Symbol::Dot), start);
        }
        let start = self.at;
        self.string(quote, start, false)
    }

    fn dollar_escape(&mut self, units: &mut Units) {
        let (text, length) = match self.rest() {
            rest if rest.starts_with("$/$") => ("/$", 3),
            rest if rest.starts_with("$/") => ("/", 2),
            rest if rest.starts_with("$$") => ("$", 2),
            _ => ("$", 1),
        };
        text.chars().for_each(|c| units.push(c));
        self.at += length;
    }

    fn escape(&mut self, quote: Quote, units: &mut Units) -> Result<()> {
        let start = self.at;
        self.at += 1;
        let next = self.peek();
        if next == Some('u') {
            let rest = &self.rest()[1..];
            let digits = rest
                .get(..4)
                .filter(|d| d.chars().all(|c| c.is_ascii_hexdigit()));
            if let Some(unit) = digits.and_then(|d| u16::from_str_radix(d, 16).ok()) {
                self.at += 5;
                units.0.push(unit);
                return Ok(());
            }
        }
        if matches!(next, Some('\n' | '\r')) {
            let windows = self.rest().starts_with("\r\n");
            self.at += if windows { 2 } else { 1 };
            return Ok(());
        }
        if matches!(quote, Quote::Slashy | Quote::DollarSlashy) {
            if quote == Quote::Slashy && next == Some('/') {
                self.at += 1;
                units.push('/');
            } else {
                units.push('\\');
            }
            return Ok(());
        }
        let simple = match next {
            Some('b') => '\u{8}',
            Some('t') => '\t',
            Some('n') => '\n',
            Some('f') => '\u{c}',
            Some('r') => '\r',
            Some('s') => ' ',
            Some(c @ ('"' | '\'' | '\\' | '$')) => c,

            Some('0'..='7') => {
                let digits = self.rest().as_bytes();
                let limit = if digits[0] <= b'3' { 3 } else { 2 };
                let length = digits
                    .iter()
                    .take(limit)
                    .take_while(|b| matches!(b, b'0'..=b'7'))
                    .count();
                let value = digits[..length]
                    .iter()
                    .fold(0, |value, b| value * 8 + u16::from(b - b'0'));
                units.0.push(value);
                self.at += length;
                return Ok(());
            }
            _ => {
                let end = self.at + next.map_or(0, char::len_utf8);
                let span = Span::new(start as u32, end as u32);
                return Err(Diagnostic::invalid("invalid escape in a string", span));
            }
        };
        self.at += 1;
        units.push(simple);
        Ok(())
    }
}
