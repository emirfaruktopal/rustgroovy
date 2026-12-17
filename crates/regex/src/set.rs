/// A set of characters.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Set {
    /// Everything between two characters, and these.
    Range(u32, u32),
    /// The same without regard to case, as far as it is ASCII.
    AnyCase(u32, u32),
    Union(Vec<Set>),
    Both(Box<Set>, Box<Set>),
    Not(Box<Set>),
    Letter,
    Uppercase,
    Lowercase,
    All,
}

const fn one(c: char) -> Set {
    Set::Range(c as u32, c as u32)
}

const fn range(from: char, to: char) -> Set {
    Set::Range(from as u32, to as u32)
}

impl Set {
    pub(crate) fn contains(&self, c: u32) -> bool {
        let is = |test: fn(char) -> bool| char::from_u32(c).is_some_and(test);
        match self {
            Self::Range(from, to) => (*from..=*to).contains(&c),
            Self::AnyCase(from, to) => {
                let range = *from..=*to;
                let other = match u8::try_from(c) {
                    Ok(c) if c.is_ascii_alphabetic() => u32::from(c ^ 0x20),
                    _ => c,
                };
                range.contains(&c) || range.contains(&other)
            }
            Self::Union(sets) => sets.iter().any(|set| set.contains(c)),
            Self::Both(a, b) => a.contains(c) && b.contains(c),
            Self::Not(set) => !set.contains(c),
            Self::Letter => is(char::is_alphabetic),
            Self::Uppercase => is(char::is_uppercase),
            Self::Lowercase => is(char::is_lowercase),
            Self::All => true,
        }
    }

    pub(crate) fn not(self) -> Self {
        Self::Not(Box::new(self))
    }

    /// Everything except line breaks.
    pub(crate) fn no_line_break() -> Self {
        Self::Union(vec![
            one('\n'),
            one('\r'),
            one('\u{85}'),
            range('\u{2028}', '\u{2029}'),
        ])
        .not()
    }

    /// The set behind `\d`, `\w` and the like.
    pub(crate) fn class(letter: char) -> Option<Self> {
        let set = match letter.to_ascii_lowercase() {
            'd' => range('0', '9'),
            'w' => Self::Union(vec![
                range('a', 'z'),
                range('A', 'Z'),
                range('0', '9'),
                one('_'),
            ]),
            's' => Self::Union(vec![one(' '), range('\t', '\r')]),
            'h' => Self::Union(vec![
                one(' '),
                one('\t'),
                one('\u{a0}'),
                one('\u{1680}'),
                one('\u{180e}'),
                range('\u{2000}', '\u{200a}'),
                one('\u{202f}'),
                one('\u{205f}'),
                one('\u{3000}'),
            ]),
            'v' => Self::Union(vec![
                range('\n', '\r'),
                one('\u{85}'),
                range('\u{2028}', '\u{2029}'),
            ]),
            _ => return None,
        };
        Some(if letter.is_ascii_uppercase() {
            set.not()
        } else {
            set
        })
    }

    /// The set behind `\p{name}`.
    pub(crate) fn property(name: &str) -> Option<Self> {
        let punctuation = || {
            vec![
                range('!', '/'),
                range(':', '@'),
                range('[', '`'),
                range('{', '~'),
            ]
        };
        let alphanumeric = || vec![range('a', 'z'), range('A', 'Z'), range('0', '9')];
        Some(match name {
            "Lower" => range('a', 'z'),
            "Upper" => range('A', 'Z'),
            "ASCII" => range('\0', '\x7f'),
            "Alpha" => Self::Union(vec![range('a', 'z'), range('A', 'Z')]),
            "Digit" => range('0', '9'),
            "Alnum" => Self::Union(alphanumeric()),
            "Punct" => Self::Union(punctuation()),
            "Graph" => range('!', '~'),
            "Print" => range(' ', '~'),
            "Blank" => Self::Union(vec![one(' '), one('\t')]),
            "Cntrl" => Self::Union(vec![range('\0', '\x1f'), one('\x7f')]),
            "XDigit" => Self::Union(vec![range('0', '9'), range('a', 'f'), range('A', 'F')]),
            "Space" => Self::Union(vec![one(' '), range('\t', '\r')]),
            "IsAlphabetic" => Self::Letter,
            "IsUppercase" | "javaUpperCase" => Self::Uppercase,
            "IsLowercase" | "javaLowerCase" => Self::Lowercase,
            _ => return None,
        })
    }
}
