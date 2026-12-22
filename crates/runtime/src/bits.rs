//! `java.util.BitSet`.

use std::fmt::{self, Display, Formatter};

const WORD: usize = u64::BITS as usize;

/// A `BitSet`. It grows in the same steps as in Java, because `size()` and `~`
/// show how large it is.
#[derive(Debug, Clone)]
pub struct BitSet {
    words: Vec<u64>,
    /// Whether the size was given by the script and still holds.
    is_sticky: bool,
}

/// The bits of a word from one place up to, but without, another.
fn mask(from: usize, to: usize) -> u64 {
    (u64::MAX << from) & (u64::MAX >> (WORD - to))
}

impl Default for BitSet {
    fn default() -> Self {
        Self {
            words: vec![0],
            is_sticky: false,
        }
    }
}

impl PartialEq for BitSet {
    fn eq(&self, other: &Self) -> bool {
        self.used() == other.used()
    }
}

impl BitSet {
    /// `new BitSet(size)`
    pub fn with_size(size: usize) -> Self {
        Self {
            words: vec![0; size.div_ceil(WORD)],
            is_sticky: true,
        }
    }

    /// The words up to the last one with a bit.
    fn used(&self) -> &[u64] {
        let used = self.words.iter().rposition(|word| *word != 0);
        &self.words[..used.map_or(0, |last| last + 1)]
    }

    fn reserve(&mut self, words: usize) {
        if self.words.len() < words {
            let size = words.max(2 * self.words.len());
            self.words.resize(size, 0);
            self.is_sticky = false;
        }
    }

    /// What `clone()` returns. In Java, this also gives up unused memory.
    pub fn copy(&mut self) -> Self {
        if !self.is_sticky {
            self.words.truncate(self.used().len());
        }
        self.clone()
    }

    /// The number of bits that there is memory for.
    pub fn size(&self) -> usize {
        self.words.len() * WORD
    }

    /// The place after the last bit.
    pub fn length(&self) -> usize {
        self.previous(self.size(), true).map_or(0, |last| last + 1)
    }

    /// The number of bits that are set.
    pub fn cardinality(&self) -> u32 {
        self.words.iter().map(|word| word.count_ones()).sum()
    }

    /// Whether a bit is set.
    pub fn get(&self, at: usize) -> bool {
        let word = self.words.get(at / WORD);
        word.is_some_and(|word| word >> (at % WORD) & 1 == 1)
    }

    /// Changes the bits from one place up to, but without, another. The
    /// arguments of `change` are a word and the bits to change in it.
    fn change(&mut self, from: usize, to: usize, change: fn(&mut u64, u64)) {
        let end = to.div_ceil(WORD).min(self.words.len());
        for (index, word) in self.words[..end].iter_mut().enumerate().skip(from / WORD) {
            let start = index * WORD;
            let bits = mask(from.max(start) - start, to.min(start + WORD) - start);
            change(word, bits);
        }
    }

    /// Sets or clears the bits from one place up to, but without, another.
    pub fn set(&mut self, from: usize, to: usize, value: bool) {
        if from == to {
            return;
        }
        if value {
            self.reserve(to.div_ceil(WORD));
            self.change(from, to, |word, bits| *word |= bits);
        } else {
            self.change(from, to, |word, bits| *word &= !bits);
        }
    }

    /// Turns the bits from one place up to, but without, another around.
    pub fn flip(&mut self, from: usize, to: usize) {
        if from != to {
            self.reserve(to.div_ceil(WORD));
            self.change(from, to, |word, bits| *word ^= bits);
        }
    }

    /// The bits from one place up to, but without, another.
    pub fn part(&self, from: usize, to: usize) -> Self {
        let to = to.min(self.length());
        if from >= to {
            return Self::with_size(0);
        }
        let mut part = Self::with_size(to - from);
        for at in from..to {
            if self.get(at) {
                part.set(at - from, at - from + 1, true);
            }
        }
        part
    }

    /// The first bit from a place on that is set or clear.
    pub fn next(&self, from: usize, value: bool) -> Option<usize> {
        let mut index = from / WORD;
        let mut keep = u64::MAX << (from % WORD);
        while let Some(word) = self.words.get(index) {
            let found = if value { *word } else { !*word } & keep;
            if found != 0 {
                return Some(index * WORD + found.trailing_zeros() as usize);
            }
            keep = u64::MAX;
            index += 1;
        }
        (!value).then(|| from.max(self.size()))
    }

    /// The last bit up to a place that is set or clear.
    pub fn previous(&self, from: usize, value: bool) -> Option<usize> {
        if from >= self.size() {
            if !value {
                return Some(from);
            }
            return self
                .size()
                .checked_sub(1)
                .and_then(|last| self.previous(last, value));
        }
        let mut keep = u64::MAX >> (WORD - 1 - from % WORD);
        for (index, word) in self.words[..=from / WORD].iter().enumerate().rev() {
            let found = if value { *word } else { !*word } & keep;
            if found != 0 {
                return Some(index * WORD + found.ilog2() as usize);
            }
            keep = u64::MAX;
        }
        None
    }

    /// Whether a bit is set in both.
    pub fn intersects(&self, other: &Self) -> bool {
        let mut pairs = self.words.iter().zip(&other.words);
        pairs.any(|(a, b)| a & b != 0)
    }

    /// `and` of Java, which changes the receiver.
    pub fn and(&mut self, other: &Self) {
        for (index, word) in self.words.iter_mut().enumerate() {
            *word &= other.words.get(index).copied().unwrap_or(0);
        }
    }

    /// `or` of Java, which changes the receiver.
    pub fn or(&mut self, other: &Self) {
        self.reserve(other.used().len());
        for (word, other) in self.words.iter_mut().zip(&other.words) {
            *word |= other;
        }
    }

    /// `xor` of Java, which changes the receiver.
    pub fn xor(&mut self, other: &Self) {
        self.reserve(other.used().len());
        for (word, other) in self.words.iter_mut().zip(&other.words) {
            *word ^= other;
        }
    }

    /// `andNot`
    pub fn and_not(&mut self, other: &Self) {
        for (word, other) in self.words.iter_mut().zip(&other.words) {
            *word &= !other;
        }
    }

    /// What `hashCode()` returns.
    pub fn java_hash(&self) -> i32 {
        let mut hash = 1234_u64;
        for (index, word) in self.used().iter().enumerate() {
            hash ^= word.wrapping_mul(index as u64 + 1);
        }
        (hash >> 32 ^ hash) as i32
    }
}

impl Display for BitSet {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let mut next = self.next(0, true);
        f.write_str("{")?;
        while let Some(at) = next {
            write!(f, "{at}")?;
            next = self.next(at + 1, true);
            if next.is_some() {
                f.write_str(", ")?;
            }
        }
        f.write_str("}")
    }
}
