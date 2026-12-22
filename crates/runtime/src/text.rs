//! Strings with the semantics of Java: sequences of UTF-16 units.

use std::cmp::Ordering;
use std::fmt;
use std::rc::Rc;

/// An immutable string. Text that only needs Latin-1 is stored in one byte per
/// unit.
#[derive(Clone, PartialEq, Eq)]
pub struct Text(Units);

#[derive(Clone, PartialEq, Eq)]
enum Units {
    Latin1(Rc<[u8]>),
    /// Only used if at least one unit does not fit in a byte, so that equal
    /// strings have equal representations.
    Wide(Rc<[u16]>),
}

impl Text {
    /// Builds a string from UTF-16 units.
    pub fn from_units(units: impl IntoIterator<Item = u16>) -> Self {
        let mut builder = TextBuilder::new();
        units.into_iter().for_each(|unit| builder.push_unit(unit));
        builder.finish()
    }

    /// The number of UTF-16 units.
    pub fn len(&self) -> usize {
        match &self.0 {
            Units::Latin1(units) => units.len(),
            Units::Wide(units) => units.len(),
        }
    }

    /// Whether the string is empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The unit at `index`.
    ///
    /// # Panics
    ///
    /// If `index` is out of bounds.
    pub fn unit(&self, index: usize) -> u16 {
        match &self.0 {
            Units::Latin1(units) => units[index].into(),
            Units::Wide(units) => units[index],
        }
    }

    /// All units in order.
    pub fn units(&self) -> impl DoubleEndedIterator<Item = u16> + ExactSizeIterator + Clone {
        (0..self.len()).map(|index| self.unit(index))
    }

    /// The part between two unit indexes.
    ///
    /// # Panics
    ///
    /// If the range is out of bounds.
    pub fn slice(&self, start: usize, end: usize) -> Self {
        match &self.0 {
            Units::Latin1(units) => Self(Units::Latin1(units[start..end].into())),
            Units::Wide(units) => Self::from_units(units[start..end].iter().copied()),
        }
    }

    /// Where `needle` first occurs at or after `from`.
    pub fn find(&self, needle: &Self, from: usize) -> Option<usize> {
        let last = self.len().checked_sub(needle.len())?;
        (from..=last).find(|&at| self.matches_at(needle, at))
    }

    /// Where `needle` last occurs at or before `from`.
    pub fn rfind(&self, needle: &Self, from: usize) -> Option<usize> {
        let last = self.len().checked_sub(needle.len())?;
        (0..=last.min(from))
            .rev()
            .find(|&at| self.matches_at(needle, at))
    }

    /// Whether `needle` occurs exactly at `at`.
    pub fn matches_at(&self, needle: &Self, at: usize) -> bool {
        let Some(end) = at
            .checked_add(needle.len())
            .filter(|&end| end <= self.len())
        else {
            return false;
        };
        match (&self.0, &needle.0) {
            (Units::Latin1(text), Units::Latin1(needle)) => text[at..end] == **needle,
            _ => (at..end).map(|i| self.unit(i)).eq(needle.units()),
        }
    }

    /// What `hashCode` returns.
    pub fn java_hash(&self) -> i32 {
        self.units().fold(0, |hash: i32, unit| {
            hash.wrapping_mul(31).wrapping_add(unit.into())
        })
    }

    /// What `compareTo` returns.
    pub fn java_compare(&self, other: &Self) -> i32 {
        for (a, b) in self.units().zip(other.units()) {
            if a != b {
                return i32::from(a) - i32::from(b);
            }
        }
        self.len() as i32 - other.len() as i32
    }

    /// The text as Rust sees it, or `None` if it has half a surrogate pair.
    pub fn to_unicode(&self) -> Option<String> {
        match &self.0 {
            Units::Latin1(units) => Some(units.iter().map(|&unit| char::from(unit)).collect()),
            Units::Wide(units) => String::from_utf16(units).ok(),
        }
    }

    /// The text as Java writes it in UTF-8: half a surrogate pair becomes `?`.
    pub fn to_output(&self) -> String {
        char::decode_utf16(self.units())
            .map(|unit| unit.unwrap_or('?'))
            .collect()
    }
}

impl rustgroovy_regex::Input for Text {
    fn units(&self) -> usize {
        self.len()
    }
    fn unit_at(&self, index: usize) -> u16 {
        self.unit(index)
    }
}

impl From<&str> for Text {
    fn from(text: &str) -> Self {
        if text.is_ascii() {
            return Self(Units::Latin1(text.as_bytes().into()));
        }
        Self::from_units(text.encode_utf16())
    }
}

impl From<String> for Text {
    fn from(text: String) -> Self {
        Self::from(text.as_str())
    }
}

impl PartialOrd for Text {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Text {
    fn cmp(&self, other: &Self) -> Ordering {
        self.units().cmp(other.units())
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.to_output())
    }
}

/// Builds a [`Text`] piece by piece.
#[derive(Debug, Clone, Default)]
pub struct TextBuilder {
    latin1: Vec<u8>,
    /// Everything, once a unit did not fit in a byte.
    wide: Option<Vec<u16>>,
}

impl TextBuilder {
    /// Starts with an empty string.
    pub fn new() -> Self {
        Self::default()
    }

    /// The number of units so far.
    pub fn len(&self) -> usize {
        self.wide.as_ref().map_or(self.latin1.len(), Vec::len)
    }

    /// The unit at `index`, if there is one.
    pub fn unit(&self, index: usize) -> Option<u16> {
        match &self.wide {
            Some(wide) => wide.get(index).copied(),
            None => self.latin1.get(index).map(|&unit| unit.into()),
        }
    }

    /// Whether nothing was added yet.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Adds one UTF-16 unit.
    pub fn push_unit(&mut self, unit: u16) {
        if let Some(wide) = &mut self.wide {
            wide.push(unit);
        } else if let Ok(byte) = u8::try_from(unit) {
            self.latin1.push(byte);
        } else {
            let mut wide: Vec<u16> = self.latin1.drain(..).map(u16::from).collect();
            wide.push(unit);
            self.wide = Some(wide);
        }
    }

    /// Adds Rust text.
    pub fn push_str(&mut self, text: &str) {
        if self.wide.is_none() && text.is_ascii() {
            self.latin1.extend_from_slice(text.as_bytes());
        } else {
            text.encode_utf16().for_each(|unit| self.push_unit(unit));
        }
    }

    /// Adds another string.
    pub fn push_text(&mut self, text: &Text) {
        match (&mut self.wide, &text.0) {
            (None, Units::Latin1(units)) => self.latin1.extend_from_slice(units),
            (Some(wide), Units::Latin1(units)) => wide.extend(units.iter().map(|&u| u16::from(u))),
            (Some(wide), Units::Wide(units)) => wide.extend_from_slice(units),
            (None, Units::Wide(units)) => units.iter().for_each(|&unit| self.push_unit(unit)),
        }
    }

    /// The finished string.
    pub fn finish(self) -> Text {
        Text(match self.wide {
            Some(wide) => Units::Wide(wide.into()),
            None => Units::Latin1(self.latin1.into()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_text_has_one_representation() {
        let wide = Text::from("aşk");
        assert_eq!(wide.slice(0, 1), Text::from("a"));
        assert_eq!(wide.len(), 3);
        assert_eq!(Text::from("é"), Text::from_units([0xe9]));
    }

    #[test]
    fn counts_utf16_units() {
        let text = Text::from("a😀");
        assert_eq!(text.len(), 3);
        assert_eq!(text.slice(0, 2).to_output(), "a?");
        assert_eq!(text.slice(0, 2).to_unicode(), None);
        assert_eq!(text.to_unicode().as_deref(), Some("a😀"));
    }

    #[test]
    fn searches() {
        let text = Text::from("abcabc");
        assert_eq!(text.find(&Text::from("bc"), 0), Some(1));
        assert_eq!(text.find(&Text::from("bc"), 2), Some(4));
        assert_eq!(text.find(&Text::from(""), 6), Some(6));
        assert_eq!(text.rfind(&Text::from("bc"), 3), Some(1));
        assert_eq!(text.find(&Text::from("ş"), 0), None);
        assert_eq!(Text::from("a").find(&text, 0), None);
    }

    #[test]
    fn hashes_and_compares_like_java() {
        assert_eq!(Text::from("hello").java_hash(), 99_162_322);
        assert_eq!(Text::from("a").java_compare(&Text::from("c")), -2);
        assert_eq!(Text::from("abc").java_compare(&Text::from("a")), 2);
    }
}
