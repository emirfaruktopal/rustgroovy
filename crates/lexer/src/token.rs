use rustgroovy_diagnostics::Span;

/// A token and where it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    /// What the token is.
    pub kind: TokenKind,
    /// Where it is.
    pub span: Span,
    /// Whether a line break that can end a statement comes before it. Line
    /// breaks inside parentheses and brackets do not count.
    pub newline_before: bool,
}

/// The kinds of tokens.
#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    /// A name, including words that are keywords only in some places.
    Name(String),
    /// A reserved word.
    Keyword(Keyword),
    /// An operator or bracket.
    Symbol(Symbol),
    /// A whole number, without its underscores and radix prefix.
    Integer {
        /// The digits.
        digits: String,
        /// 2, 8, 10 or 16.
        radix: u32,
        /// The type suffix in upper case.
        suffix: Option<char>,
    },
    /// A number with a fraction, exponent or floating-point suffix.
    Decimal {
        /// The number without underscores and suffix.
        text: String,
        /// The type suffix in upper case.
        suffix: Option<char>,
    },
    /// A string without embedded expressions.
    String(String),
    /// The text before the first embedded expression. The expression's tokens
    /// follow: a dotted name, or anything between braces.
    GStringStart(String),
    /// The text between two embedded expressions.
    GStringMiddle(String),
    /// The text after the last embedded expression.
    GStringEnd(String),
    /// The end of the source.
    End,
}

macro_rules! fixed_tokens {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $text:literal,)* }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #[allow(missing_docs, reason = "the text says it all")]
        pub enum $name { $($variant,)* }

        impl $name {
            pub(crate) const ALL: &[Self] = &[$(Self::$variant,)*];

            /// The token as it is written.
            pub fn text(self) -> &'static str {
                match self { $(Self::$variant => $text,)* }
            }
        }
    };
}

fixed_tokens! {
    /// Words that cannot be used as names.
    Keyword {
        Abstract = "abstract", As = "as", Assert = "assert", Boolean = "boolean",
        Break = "break", Byte = "byte", Case = "case", Catch = "catch", Char = "char",
        Class = "class", Const = "const", Continue = "continue", Def = "def",
        Default = "default", Do = "do", Double = "double", Else = "else", Enum = "enum",
        Extends = "extends", False = "false", Final = "final", Finally = "finally",
        Float = "float", For = "for", Goto = "goto", If = "if", Implements = "implements",
        Import = "import", In = "in", Instanceof = "instanceof", Int = "int",
        Interface = "interface", Long = "long", Native = "native", New = "new",
        Null = "null", Package = "package", Private = "private", Protected = "protected",
        Public = "public", Return = "return", Short = "short", Static = "static",
        Strictfp = "strictfp", Super = "super", Switch = "switch",
        Synchronized = "synchronized", This = "this", Throw = "throw", Throws = "throws",
        Transient = "transient", True = "true", Try = "try", Void = "void",
        Volatile = "volatile", While = "while",
    }
}

fixed_tokens! {
    /// Operators and brackets. Right shifts arrive as separate `>` tokens.
    /// Longer symbols come first, so that the lexer tries them first.
    Symbol {
        ShiftRightUnsignedAssign = ">>>=",
        RangeExclusive = "<..<",
        SafeChainDot = "??.", Spaceship = "<=>", Identical = "===", NotIdentical = "!==",
        RegexMatch = "==~", Implies = "==>", PowerAssign = "**=", ShiftLeftAssign = "<<=",
        ShiftRightAssign = ">>=", RangeExclusiveRight = "..<", RangeExclusiveLeft = "<..",
        Ellipsis = "...",
        SafeDot = "?.", SpreadDot = "*.", MethodPointer = ".&", MethodReference = "::",
        Elvis = "?:", ElvisAssign = "?=", SafeIndex = "?[", Equal = "==", NotEqual = "!=",
        RegexFind = "=~", LessEqual = "<=", GreaterEqual = ">=", And = "&&", Or = "||",
        Increment = "++", Decrement = "--", Power = "**", ShiftLeft = "<<", Arrow = "->",
        Range = "..", AddAssign = "+=", SubtractAssign = "-=", MultiplyAssign = "*=",
        DivideAssign = "/=", RemainderAssign = "%=", AndAssign = "&=", OrAssign = "|=",
        XorAssign = "^=",
        ParenOpen = "(", ParenClose = ")", BracketOpen = "[", BracketClose = "]",
        BraceOpen = "{", BraceClose = "}", Comma = ",", Semicolon = ";", Dot = ".",
        Colon = ":", Question = "?", At = "@", Assign = "=", Not = "!", BitNot = "~",
        Less = "<", Greater = ">", Plus = "+", Minus = "-", Star = "*", Slash = "/",
        Percent = "%", BitAnd = "&", BitOr = "|", Caret = "^",
    }
}
