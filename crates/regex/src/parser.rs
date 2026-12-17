use crate::set::Set;
use crate::{Assertion, Error, Regex, Step};

type Result<T> = std::result::Result<T, Error>;

/// More steps than this are refused. Repeating a group copies its steps.
const MAX_STEPS: usize = 100_000;
const MAX_DEPTH: usize = 200;

#[derive(Debug, Clone)]
enum Node {
    Empty,
    Char(u32),
    Set(Set),
    Sequence(Vec<Node>),
    Choice(Vec<Node>),
    Group(usize, Box<Node>),
    Repeat {
        node: Box<Node>,
        min: usize,
        max: usize,
        kind: Kind,
    },
    Assert(Assertion),
    Reference(usize, bool),
    Ahead(Box<Node>, bool),
    Behind(Box<Node>, bool),
    Atomic(Box<Node>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Greedy,
    Lazy,
    Possessive,
}

#[derive(Debug, Clone, Copy, Default)]
struct Flags {
    ignore_case: bool,
    multiline: bool,
    dot_all: bool,
    comments: bool,
}

struct Parser {
    text: Vec<u32>,
    /// The index of each character in units.
    units: Vec<usize>,
    at: usize,
    flags: Flags,
    groups: usize,
    names: Vec<(String, usize)>,
    depth: usize,
}

pub(crate) fn parse(pattern: &[u16]) -> Result<Regex> {
    let result = parse_pattern(pattern);
    let quote = [u16::from(b'\\'), u16::from(b'Q')];
    if matches!(result, Err(Error::Invalid { .. })) && pattern.windows(2).any(|w| w == quote) {
        // Java rewrites quoted text first and counts in the result.
        return unsupported("an invalid regular expression with \\Q");
    }
    result
}

fn parse_pattern(pattern: &[u16]) -> Result<Regex> {
    let mut text = Vec::new();
    let mut units = Vec::new();
    let mut at = 0;
    for c in char::decode_utf16(pattern.iter().copied()) {
        units.push(at);
        let c = match c {
            Ok(c) => c as u32,
            Err(half) => half.unpaired_surrogate().into(),
        };
        at += if c > 0xffff { 2 } else { 1 };
        text.push(c);
    }
    units.push(at);
    let mut parser = Parser {
        text,
        units,
        at: 0,
        flags: Flags::default(),
        groups: 1,
        names: Vec::new(),
        depth: 0,
    };
    let node = parser.choice()?;
    if parser.at < parser.text.len() {
        // Only a `)` ends a choice early.
        return Err(Error::Invalid {
            message: "Unmatched closing ')'".into(),
            index: parser.units[parser.at].checked_sub(1),
        });
    }
    let mut compiler = Compiler {
        program: Vec::new(),
        marks: 0,
    };
    compiler.node(&node)?;
    compiler.push(Step::Done)?;
    Ok(Regex {
        pattern: pattern.to_vec(),
        program: compiler.program,
        groups: parser.groups,
        names: parser.names,
        marks: compiler.marks,
    })
}

fn unsupported<T>(feature: &str) -> Result<T> {
    Err(Error::Unsupported(feature.into()))
}

fn is(c: Option<u32>, expected: char) -> bool {
    c == Some(expected as u32)
}

impl Parser {
    fn peek(&self) -> Option<u32> {
        self.text.get(self.at).copied()
    }

    fn peek_char(&self) -> Option<char> {
        self.peek().and_then(char::from_u32)
    }

    fn ahead(&self, offset: usize) -> Option<u32> {
        self.text.get(self.at + offset).copied()
    }

    fn eat(&mut self, c: char) -> bool {
        let found = is(self.peek(), c);
        self.at += usize::from(found);
        found
    }

    fn invalid<T>(&self, message: &str, at: usize) -> Result<T> {
        Err(Error::Invalid {
            message: message.into(),
            index: Some(self.units[at.min(self.text.len())]),
        })
    }

    /// Skips white space and comments if they are allowed here.
    fn skip_comments(&mut self) {
        while self.flags.comments
            && let Some(c) = self.peek_char()
        {
            if c == '#' {
                while self.peek_char().is_some_and(|c| !matches!(c, '\n' | '\r')) {
                    self.at += 1;
                }
            } else if matches!(c, ' ' | '\t'..='\r') {
                self.at += 1;
            } else {
                break;
            }
        }
    }

    fn choice(&mut self) -> Result<Node> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return unsupported("regular expressions nested this deeply");
        }
        let mut choices = vec![self.sequence()?];
        while self.eat('|') {
            choices.push(self.sequence()?);
        }
        self.depth -= 1;
        Ok(match choices.len() {
            1 => choices.remove(0),
            _ => Node::Choice(choices),
        })
    }

    fn sequence(&mut self) -> Result<Node> {
        let mut nodes = Vec::new();
        loop {
            self.skip_comments();
            match self.peek_char() {
                None if self.peek().is_none() => break,
                Some('|' | ')') => break,
                _ => {}
            }
            let quoted = self.quoted();
            let Some(last) = quoted.last().copied() else {
                if self.ends_quote() {
                    continue;
                }
                let node = self.atom()?;
                let node = self.repeated(node)?;
                nodes.push(node);
                continue;
            };
            // Only the last character of a quoted text is repeated.
            for c in &quoted[..quoted.len() - 1] {
                nodes.push(self.char(*c));
            }
            let node = self.char(last);
            let node = self.repeated(node)?;
            nodes.push(node);
        }
        Ok(match nodes.len() {
            0 => Node::Empty,
            1 => nodes.remove(0),
            _ => Node::Sequence(nodes),
        })
    }

    /// Takes the characters between `\Q` and `\E`.
    fn quoted(&mut self) -> Vec<u32> {
        if !(is(self.peek(), '\\') && is(self.ahead(1), 'Q')) {
            return Vec::new();
        }
        self.at += 2;
        let start = self.at;
        while self.at < self.text.len() && !(is(self.peek(), '\\') && is(self.ahead(1), 'E')) {
            self.at += 1;
        }
        let quoted = self.text[start..self.at].to_vec();
        self.at = (self.at + 2).min(self.text.len());
        quoted
    }

    /// Whether an empty `\Q\E` was just taken.
    fn ends_quote(&self) -> bool {
        self.at >= 4
            && self.text[self.at - 4..self.at]
                .iter()
                .copied()
                .eq("\\Q\\E".chars().map(u32::from))
    }

    fn char(&self, c: u32) -> Node {
        let is_letter = u8::try_from(c).is_ok_and(|c| c.is_ascii_alphabetic());
        if self.flags.ignore_case && is_letter {
            Node::Set(Set::AnyCase(c, c))
        } else {
            Node::Char(c)
        }
    }

    fn set(&self, set: Option<Set>) -> Option<Node> {
        set.map(Node::Set)
    }

    fn atom(&mut self) -> Result<Node> {
        let start = self.at;
        let code = self.peek().expect("not at the end");
        self.at += 1;
        Ok(match char::from_u32(code).unwrap_or('\0') {
            '(' => return self.group(),
            '[' => Node::Set(self.class()?),
            '.' if self.flags.dot_all => Node::Set(Set::All),
            '.' => Node::Set(Set::no_line_break()),
            '^' if self.flags.multiline => Node::Assert(Assertion::LineStart),
            '^' => Node::Assert(Assertion::Start),
            '$' if self.flags.multiline => Node::Assert(Assertion::LineEnd),
            '$' => Node::Assert(Assertion::LastLineEnd),
            c @ ('*' | '+' | '?') => {
                return self.invalid(&format!("Dangling meta character '{c}'"), start);
            }
            '\\' => return self.escape(),
            _ => self.char(code),
        })
    }

    fn escape(&mut self) -> Result<Node> {
        let Some(c) = self.peek_char() else {
            return unsupported("a regular expression that ends with a backslash");
        };
        if let Some(set) = Set::class(c) {
            self.at += 1;
            return Ok(Node::Set(set));
        }
        let assertion = match c {
            'A' => Some(Assertion::Start),
            'Z' => Some(Assertion::LastLineEnd),
            'z' => Some(Assertion::End),
            'b' if !is(self.ahead(1), '{') => Some(Assertion::WordBoundary),
            'B' => Some(Assertion::NoWordBoundary),
            'G' => Some(Assertion::PreviousEnd),
            _ => None,
        };
        if let Some(assertion) = assertion {
            self.at += 1;
            return Ok(Node::Assert(assertion));
        }
        match c {
            '1'..='9' => {
                self.at += 1;
                let mut group = c as usize - '0' as usize;
                // Further digits count while there are that many groups.
                while let Some(digit) = self.peek_char().and_then(|c| c.to_digit(10)) {
                    let longer = group * 10 + digit as usize;
                    if longer >= self.groups {
                        break;
                    }
                    group = longer;
                    self.at += 1;
                }
                if group >= self.groups {
                    return unsupported("a reference to a group that comes later");
                }
                Ok(Node::Reference(group, self.flags.ignore_case))
            }
            'k' => {
                self.at += 1;
                if !self.eat('<') {
                    return self.invalid(
                        "\\k is not followed by '<' for named capturing group",
                        self.at,
                    );
                }
                let name = self.group_name()?;
                match self.names.iter().find(|(known, _)| *known == name) {
                    Some((_, group)) => Ok(Node::Reference(*group, self.flags.ignore_case)),
                    None => self.invalid(
                        &format!("named capturing group <{name}> does not exist"),
                        self.at - 1,
                    ),
                }
            }
            'R' => {
                self.at += 1;
                let newline = Node::Sequence(vec![Node::Char(0x0d), Node::Char(0x0a)]);
                let single = Set::class('v').map(Node::Set);
                Ok(Node::Choice([newline].into_iter().chain(single).collect()))
            }
            'p' | 'P' => {
                let set = self.property()?;
                Ok(self.set(Some(set)).unwrap_or(Node::Empty))
            }
            _ => {
                let c = self.escaped_char()?;
                Ok(self.char(c))
            }
        }
    }

    /// `\p{name}`, after the backslash.
    fn property(&mut self) -> Result<Set> {
        let negative = is(self.peek(), 'P');
        self.at += 1;
        let start = self.at;
        let name: String = if self.eat('{') {
            let rest = self.text[self.at..].iter();
            let name = rest.map_while(|c| char::from_u32(*c).filter(|c| *c != '}'));
            let name: String = name.collect();
            self.at += name.chars().count() + 1;
            name
        } else {
            let name = self.peek_char().into_iter().collect();
            self.at += 1;
            name
        };
        if self.at > self.text.len() {
            return self.invalid("Unclosed character family", start);
        }
        let Some(set) = Set::property(&name) else {
            return unsupported(&format!("\\p{{{name}}} in regular expressions"));
        };
        if self.flags.ignore_case {
            return unsupported("\\p without regard to case");
        }
        Ok(if negative { set.not() } else { set })
    }

    /// An escape that stands for one character, after the backslash.
    fn escaped_char(&mut self) -> Result<u32> {
        let start = self.at;
        let Some(c) = self.peek() else {
            return unsupported("a regular expression that ends with a backslash");
        };
        self.at += 1;
        Ok(match char::from_u32(c).unwrap_or('\0') {
            't' => 0x09,
            'n' => 0x0a,
            'r' => 0x0d,
            'f' => 0x0c,
            'a' => 0x07,
            'e' => 0x1b,
            'x' => match self.hexadecimal(2) {
                Some(code) => code,
                None => return unsupported("this \\x in regular expressions"),
            },
            'u' => match self.hexadecimal(4) {
                Some(code) if !(0xd800..0xe000).contains(&code) => code,
                Some(_) => return unsupported("surrogates in regular expressions"),
                None => return self.invalid("Illegal Unicode escape sequence", self.at),
            },
            'E' => return unsupported("\\E without \\Q"),
            c if c.is_ascii_alphanumeric() => {
                if matches!(c, '0' | 'c' | 'N' | 'X' | 'b') {
                    return unsupported(&format!("\\{c} in regular expressions"));
                }
                return self.invalid("Illegal/unsupported escape sequence", start);
            }
            _ => c,
        })
    }

    fn hexadecimal(&mut self, digits: usize) -> Option<u32> {
        let mut code = 0;
        for offset in 0..digits {
            let c = self.ahead(offset).and_then(char::from_u32)?;
            code = code * 16 + c.to_digit(16)?;
        }
        self.at += digits;
        Some(code)
    }

    /// A character class after its `[`.
    fn class(&mut self) -> Result<Set> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return unsupported("regular expressions nested this deeply");
        }
        let negative = self.eat('^');
        let mut sets: Vec<Set> = Vec::new();
        let mut limits: Vec<Set> = Vec::new();
        loop {
            self.skip_comments();
            let Some(code) = self.peek() else {
                return self.invalid(
                    "Unclosed character class",
                    self.text.len().saturating_sub(1),
                );
            };
            match char::from_u32(code).unwrap_or('\0') {
                ']' if !sets.is_empty() || !limits.is_empty() => {
                    self.at += 1;
                    break;
                }
                '[' => {
                    self.at += 1;
                    sets.push(self.class()?);
                }
                '&' if is(self.ahead(1), '&') => {
                    self.at += 2;
                    if sets.is_empty() || is(self.peek(), '&') || is(self.peek(), ']') {
                        return unsupported("this use of && in regular expressions");
                    }
                    limits.push(Set::Union(std::mem::take(&mut sets)));
                }
                '\\' if is(self.ahead(1), 'Q') => {
                    let quoted = self.quoted();
                    sets.extend(quoted.iter().map(|c| self.class_range(*c, *c)));
                }
                '\\' if self.class_escape().is_some() => {
                    let set = self.class_escape();
                    self.at += 2;
                    sets.extend(set);
                }
                '\\' if is(self.ahead(1), 'p') || is(self.ahead(1), 'P') => {
                    self.at += 1;
                    sets.push(self.property()?);
                }
                _ => {
                    let start = self.at;
                    let from = self.class_char()?;
                    let ranges = is(self.peek(), '-')
                        && self.ahead(1).is_some()
                        && !is(self.ahead(1), ']')
                        && !is(self.ahead(1), '[');
                    if !ranges {
                        sets.push(self.class_range(from, from));
                        continue;
                    }
                    self.at += 1;
                    if is(self.peek(), '\\')
                        && (self.class_escape().is_some()
                            || is(self.ahead(1), 'p')
                            || is(self.ahead(1), 'Q'))
                    {
                        return unsupported("this range in a regular expression");
                    }
                    let to = self.class_char()?;
                    if to < from {
                        return self.invalid("Illegal character range", start + 2);
                    }
                    sets.push(self.class_range(from, to));
                }
            }
        }
        self.depth -= 1;
        let mut set = Set::Union(sets);
        for limit in limits {
            set = Set::Both(Box::new(limit), Box::new(set));
        }
        Ok(if negative { set.not() } else { set })
    }

    fn class_escape(&self) -> Option<Set> {
        self.ahead(1).and_then(char::from_u32).and_then(Set::class)
    }

    fn class_char(&mut self) -> Result<u32> {
        if self.eat('\\') {
            return self.escaped_char();
        }
        let c = self.peek().expect("the caller checked for the end");
        self.at += 1;
        Ok(c)
    }

    fn class_range(&self, from: u32, to: u32) -> Set {
        if self.flags.ignore_case {
            Set::AnyCase(from, to)
        } else {
            Set::Range(from, to)
        }
    }

    fn group_name(&mut self) -> Result<String> {
        let start = self.at;
        let mut name = String::new();
        while let Some(c) = self.peek_char().filter(char::is_ascii_alphanumeric) {
            name.push(c);
            self.at += 1;
        }
        if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
            let message = "capturing group name does not start with a Latin letter";
            return self.invalid(message, start);
        }
        if !self.eat('>') {
            let message = "named capturing group is missing trailing '>'";
            return self.invalid(message, self.at);
        }
        Ok(name)
    }

    /// A group after its `(`.
    fn group(&mut self) -> Result<Node> {
        let flags = self.flags;
        if !self.eat('?') {
            let group = self.groups;
            self.groups += 1;
            let node = self.group_end(flags)?;
            return Ok(Node::Group(group, Box::new(node)));
        }
        let start = self.at;
        let c = self.peek_char();
        self.at += 1;
        match c {
            Some(':') => self.plain_group_end(flags),
            Some('=') => Ok(Node::Ahead(Box::new(self.group_end(flags)?), false)),
            Some('!') => Ok(Node::Ahead(Box::new(self.group_end(flags)?), true)),
            Some('>') => Ok(Node::Atomic(Box::new(self.group_end(flags)?))),
            Some('<') if is(self.peek(), '=') || is(self.peek(), '!') => {
                let negative = is(self.peek(), '!');
                self.at += 1;
                let node = self.group_end(flags)?;
                let is_bounded = matches!(width(&node), Some((_, Some(_))));
                if !is_bounded || repeats_group(&node) {
                    return unsupported("this lookbehind in a regular expression");
                }
                Ok(Node::Behind(Box::new(node), negative))
            }
            Some('<') => {
                let name = self.group_name()?;
                if self.names.iter().any(|(known, _)| *known == name) {
                    let message = format!("Named capturing group <{name}> is already defined");
                    return self.invalid(&message, self.at - 1);
                }
                let group = self.groups;
                self.groups += 1;
                self.names.push((name, group));
                let node = self.group_end(flags)?;
                Ok(Node::Group(group, Box::new(node)))
            }
            _ => {
                self.at = start;
                let mut on = true;
                loop {
                    let c = self.peek_char();
                    self.at += 1;
                    match c {
                        Some('-') => on = false,
                        Some('i') => self.flags.ignore_case = on,
                        Some('m') => self.flags.multiline = on,
                        Some('s') => self.flags.dot_all = on,
                        Some('x') => self.flags.comments = on,
                        Some('d' | 'u' | 'U' | 'c') => {
                            return unsupported("this flag in regular expressions");
                        }
                        // The flags apply to the rest of the group around this.
                        Some(')') => return Ok(Node::Empty),
                        Some(':') => return self.plain_group_end(flags),
                        _ => return unsupported("this group in a regular expression"),
                    }
                }
            }
        }
    }

    /// The rest of a group that is not remembered. It stays a node of its own
    /// when there is only a remembered group in it.
    fn plain_group_end(&mut self, flags: Flags) -> Result<Node> {
        Ok(match self.group_end(flags)? {
            node @ Node::Group(..) => Node::Sequence(vec![node]),
            node => node,
        })
    }

    /// The rest of a group. Its flags end with it.
    fn group_end(&mut self, flags: Flags) -> Result<Node> {
        let node = self.choice()?;
        if !self.eat(')') {
            return self.invalid("Unclosed group", self.text.len());
        }
        self.flags = flags;
        Ok(node)
    }

    /// Takes the quantifiers after a node.
    fn repeated(&mut self, mut node: Node) -> Result<Node> {
        loop {
            self.skip_comments();
            let (min, max) = match self.peek_char() {
                Some('*') => (0, usize::MAX),
                Some('+') => (1, usize::MAX),
                Some('?') => (0, 1),
                Some('{') => {
                    let start = self.at;
                    self.at += 1;
                    let Some(min) = self.number()? else {
                        return self.invalid("Illegal repetition", start);
                    };
                    let max = if !self.eat(',') {
                        min
                    } else if is(self.peek(), '}') {
                        usize::MAX
                    } else {
                        match self.number()? {
                            Some(max) => max,
                            None => return self.invalid("Unclosed counted closure", self.at),
                        }
                    };
                    if !is(self.peek(), '}') {
                        return self.invalid("Unclosed counted closure", self.at);
                    }
                    if max < min {
                        return self.invalid("Illegal repetition range", self.at);
                    }
                    (min, max)
                }
                _ => return Ok(node),
            };
            let is_counted = is(self.peek(), '}');
            self.at += 1;
            let kind = if self.eat('?') {
                Kind::Lazy
            } else if self.eat('+') {
                Kind::Possessive
            } else {
                Kind::Greedy
            };
            // Java repeats an assertion or a set of flags in ways of its own, and
            // `{0,1}` is not the same as `?` for groups.
            if matches!(node, Node::Assert(_) | Node::Empty | Node::Repeat { .. })
                || is_counted
                    && (min, max) == (0, 1)
                    && !matches!(node, Node::Char(_) | Node::Set(_))
            {
                return unsupported("repeating this part of a regular expression");
            }
            let can_be_empty = width(&node).is_none_or(|(min, _)| min == 0);
            if can_be_empty && (min, max) != (0, 1) {
                return unsupported("repeating a part of a regular expression that can be empty");
            }
            node = Node::Repeat {
                node: Box::new(node),
                min,
                max,
                kind,
            };
        }
    }

    fn number(&mut self) -> Result<Option<usize>> {
        let mut number = None;
        while let Some(digit) = self.peek_char().and_then(|c| c.to_digit(10)) {
            let longer = number.unwrap_or(0) * 10 + digit as usize;
            if longer > i32::MAX as usize {
                return self.invalid("Illegal repetition range", self.at);
            }
            number = Some(longer);
            self.at += 1;
        }
        Ok(number)
    }
}

/// Whether there is only one way to match a node at a place.
fn is_deterministic(node: &Node) -> bool {
    match node {
        Node::Choice(_) => false,
        Node::Repeat { node, min, max, .. } => min == max && is_deterministic(node),
        Node::Sequence(nodes) => nodes.iter().all(is_deterministic),
        Node::Group(_, node) | Node::Atomic(node) => is_deterministic(node),
        _ => true,
    }
}

/// Whether more than a single character is repeated somewhere.
fn repeats_group(node: &Node) -> bool {
    match node {
        Node::Repeat { node, .. } => !matches!(**node, Node::Char(_) | Node::Set(_)),
        Node::Sequence(nodes) | Node::Choice(nodes) => nodes.iter().any(repeats_group),
        Node::Group(_, node) | Node::Atomic(node) => repeats_group(node),
        Node::Ahead(node, _) | Node::Behind(node, _) => repeats_group(node),
        Node::Empty | Node::Char(_) | Node::Set(_) | Node::Assert(_) | Node::Reference(..) => false,
    }
}

/// The least and most units that a node can match.
fn width(node: &Node) -> Option<(usize, Option<usize>)> {
    Some(match node {
        Node::Empty | Node::Assert(_) | Node::Ahead(..) | Node::Behind(..) => (0, Some(0)),
        Node::Char(c) => {
            let units = if *c > 0xffff { 2 } else { 1 };
            (units, Some(units))
        }
        Node::Set(_) => (1, Some(2)),
        Node::Sequence(nodes) => nodes.iter().try_fold((0, Some(0)), |(min, max), node| {
            let (a, b) = width(node)?;
            Some((min + a, max.zip(b).map(|(max, b)| max + b)))
        })?,
        Node::Choice(nodes) => {
            let widths: Vec<_> = nodes.iter().map(width).collect::<Option<_>>()?;
            let min = widths.iter().map(|(min, _)| *min).min()?;
            let max = widths
                .iter()
                .try_fold(0, |max, (_, other)| other.map(|other| max.max(other)));
            (min, max)
        }
        Node::Group(_, node) | Node::Atomic(node) => width(node)?,
        Node::Repeat { node, min, max, .. } => {
            let (a, b) = width(node)?;
            let max = if *max == usize::MAX {
                None
            } else {
                b.and_then(|b| b.checked_mul(*max))
            };
            (a * min, max)
        }
        Node::Reference(..) => return None,
    })
}

struct Compiler {
    program: Vec<Step>,
    marks: usize,
}

impl Compiler {
    fn push(&mut self, step: Step) -> Result<usize> {
        if self.program.len() >= MAX_STEPS {
            return unsupported("regular expressions this large");
        }
        self.program.push(step);
        Ok(self.program.len() - 1)
    }

    fn mark(&mut self) -> usize {
        self.marks += 1;
        self.marks - 1
    }

    /// Adds steps that run on their own. The first one gets to know the end.
    fn inner(&mut self, node: &Node, step: impl Fn(usize) -> Step) -> Result<()> {
        let start = self.push(step(0))?;
        self.node(node)?;
        self.push(Step::Done)?;
        self.program[start] = step(self.program.len());
        Ok(())
    }

    fn node(&mut self, node: &Node) -> Result<()> {
        match node {
            Node::Empty => {}
            Node::Char(c) => {
                self.push(Step::Char(*c))?;
            }
            Node::Set(set) => {
                self.push(Step::Set(set.clone()))?;
            }
            Node::Sequence(nodes) => {
                for node in nodes {
                    self.node(node)?;
                }
            }
            Node::Choice(nodes) => {
                let mut jumps = Vec::new();
                for (index, node) in nodes.iter().enumerate() {
                    if index + 1 == nodes.len() {
                        self.node(node)?;
                        break;
                    }
                    let split = self.push(Step::Split(0, 0))?;
                    self.node(node)?;
                    jumps.push(self.push(Step::Jump(0))?);
                    self.program[split] = Step::Split(split + 1, self.program.len());
                }
                for jump in jumps {
                    self.program[jump] = Step::Jump(self.program.len());
                }
            }
            Node::Group(group, node) => {
                let mark = self.mark();
                self.push(Step::Mark(mark))?;
                self.node(node)?;
                self.push(Step::Close {
                    group: *group,
                    mark,
                })?;
            }
            Node::Assert(assertion) => {
                self.push(Step::Assert(*assertion))?;
            }
            Node::Reference(group, ignore_case) => {
                self.push(Step::Reference {
                    group: *group,
                    ignore_case: *ignore_case,
                })?;
            }
            Node::Ahead(node, negative) => {
                let negative = *negative;
                self.inner(node, |end| Step::Ahead { end, negative })?;
            }
            Node::Behind(node, negative) => {
                let negative = *negative;
                let (min, max) = match width(node) {
                    Some((min, Some(max))) => (min, max),
                    _ => return unsupported("this lookbehind in a regular expression"),
                };
                self.inner(node, |end| Step::Behind {
                    end,
                    negative,
                    min,
                    max,
                })?;
            }
            Node::Atomic(node) => self.inner(node, Step::Atomic)?,
            Node::Repeat {
                node,
                min,
                max,
                kind: Kind::Possessive,
            } => {
                // Java does not try other ways to match a single round.
                let round = match **node {
                    Node::Char(_) | Node::Set(_) => node.clone(),
                    _ => Box::new(Node::Atomic(node.clone())),
                };
                let greedy = Node::Repeat {
                    node: round,
                    min: *min,
                    max: *max,
                    kind: Kind::Greedy,
                };
                self.inner(&greedy, Step::Atomic)?;
            }
            Node::Repeat {
                node,
                min,
                max,
                kind,
            } => self.repeat(node, *min, *max, *kind == Kind::Lazy)?,
        }
        Ok(())
    }

    /// Adds one round of a repetition. If there is only one way to match it,
    /// Java does not go back into it. The groups inside stay when later steps
    /// fail.
    fn round(&mut self, node: &Node) -> Result<()> {
        if !is_deterministic(node) {
            return self.node(node);
        }
        let Node::Group(group, inner) = node else {
            return self.inner(node, Step::Atomic);
        };
        let mark = self.mark();
        self.push(Step::Mark(mark))?;
        self.inner(inner, Step::Atomic)?;
        self.push(Step::Close {
            group: *group,
            mark,
        })?;
        Ok(())
    }

    fn repeat(&mut self, node: &Node, min: usize, max: usize, lazy: bool) -> Result<()> {
        let set = match node {
            Node::Set(set) => Some(set.clone()),
            Node::Char(c) => Some(Set::Range(*c, *c)),
            _ => None,
        };
        if let Some(set) = set {
            let step = Step::Repeat {
                set,
                min,
                max,
                lazy,
            };
            self.push(step)?;
            return Ok(());
        }
        let split = |inside, outside| {
            if lazy {
                Step::Split(outside, inside)
            } else {
                Step::Split(inside, outside)
            }
        };
        if (min, max) == (0, 1) {
            let start = self.push(Step::Split(0, 0))?;
            self.node(node)?;
            self.program[start] = split(start + 1, self.program.len());
            return Ok(());
        }
        for _ in 0..min {
            self.round(node)?;
        }
        if max == usize::MAX {
            let mark = self.mark();
            let start = self.push(Step::Split(0, 0))?;
            self.push(Step::Mark(mark))?;
            self.round(node)?;
            let exit = self.push(Step::ExitIfEmpty(mark, 0))?;
            self.push(Step::Jump(start))?;
            let end = self.program.len();
            self.program[start] = split(start + 1, end);
            self.program[exit] = Step::ExitIfEmpty(mark, end);
            return Ok(());
        }
        let mut splits = Vec::new();
        for _ in min..max {
            splits.push(self.push(Step::Split(0, 0))?);
            self.round(node)?;
        }
        let end = self.program.len();
        for at in splits {
            self.program[at] = split(at + 1, end);
        }
        Ok(())
    }
}
