//! Regular expressions with the syntax and behavior of `java.util.regex`.
//!
//! Like Java, this tries alternatives one after the other and takes the first
//! that fits. Anything Java accepts but this crate does not is reported as
//! [`Error::Unsupported`], so that a pattern never silently means something
//! else.

mod matcher;
mod parser;
mod set;

use std::fmt;

use set::Set;

/// Text as a sequence of UTF-16 units.
pub trait Input {
    /// The number of units.
    fn units(&self) -> usize;
    /// The unit at an index below [`units`](Self::units).
    fn unit_at(&self, index: usize) -> u16;
}

impl Input for [u16] {
    fn units(&self) -> usize {
        self.len()
    }
    fn unit_at(&self, index: usize) -> u16 {
        self[index]
    }
}

/// Why a pattern cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Java rejects it too.
    Invalid {
        /// What is wrong.
        message: String,
        /// The unit of the pattern where Java notices it.
        index: Option<usize>,
    },
    /// Java may accept it.
    Unsupported(String),
}

/// The start and end of each group of a match. Group 0 is the whole match.
pub type Groups = Vec<Option<(usize, usize)>>;

/// A pattern that is ready to use.
#[derive(Clone)]
pub struct Regex {
    pattern: Vec<u16>,
    program: Vec<Step>,
    /// The number of groups, with the whole match as the first.
    groups: usize,
    names: Vec<(String, usize)>,
    /// How many positions loops have to remember.
    marks: usize,
}

/// One step of a program.
#[derive(Debug, Clone)]
enum Step {
    Char(u32),
    Set(Set),
    /// Goes on at the first place, or at the second one if that fails.
    Split(usize, usize),
    Jump(usize),
    /// Remembers a group that started at the mark.
    Close {
        group: usize,
        mark: usize,
    },
    /// Repeats a set as often as possible, or as rarely if `lazy`.
    Repeat {
        set: Set,
        min: usize,
        max: usize,
        lazy: bool,
    },
    /// Remembers where a group or a round of a loop starts.
    Mark(usize),
    /// Goes to a place if nothing was matched since the mark.
    ExitIfEmpty(usize, usize),
    Assert(Assertion),
    Reference {
        group: usize,
        ignore_case: bool,
    },
    /// Runs the steps up to a place on their own. They must match, or not.
    Ahead {
        end: usize,
        negative: bool,
    },
    Behind {
        end: usize,
        negative: bool,
        min: usize,
        max: usize,
    },
    /// Runs the steps up to a place without trying alternatives later.
    Atomic(usize),
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Assertion {
    Start,
    End,
    /// The end, or before a line break at the end.
    LastLineEnd,
    LineStart,
    LineEnd,
    WordBoundary,
    NoWordBoundary,
    /// Where the previous match ended.
    PreviousEnd,
}

impl Regex {
    /// Reads a pattern.
    pub fn new(pattern: &[u16]) -> Result<Self, Error> {
        parser::parse(pattern)
    }

    /// The pattern as written.
    pub fn pattern(&self) -> &[u16] {
        &self.pattern
    }

    /// The number of groups without the whole match.
    pub fn group_count(&self) -> usize {
        self.groups - 1
    }

    /// The number of a named group.
    pub fn group(&self, name: &str) -> Option<usize> {
        let found = self.names.iter().find(|(known, _)| known == name);
        found.map(|(_, group)| *group)
    }

    /// Finds the first match that starts at or after `from`. `last` is where
    /// the previous match ended, or also `from`.
    pub fn find<I: Input + ?Sized>(&self, text: &I, from: usize, last: usize) -> Option<Groups> {
        matcher::run(self, text, from..=text.units(), last, false)
    }

    /// Matches the whole text.
    pub fn matches<I: Input + ?Sized>(&self, text: &I) -> Option<Groups> {
        matcher::run(self, text, 0..=0, 0, true)
    }

    /// Finds a match that starts at the beginning.
    pub fn looking_at<I: Input + ?Sized>(&self, text: &I) -> Option<Groups> {
        matcher::run(self, text, 0..=0, 0, false)
    }
}

impl fmt::Debug for Regex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Regex({:?})", String::from_utf16_lossy(&self.pattern))
    }
}
