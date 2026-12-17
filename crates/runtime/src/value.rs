use std::rc::Rc;

use num_bigint::BigInt;

use crate::{
    BigDecimal, Class, Handle, Heap, Text, TextBuilder, double_to_string, float_to_string,
};

/// A Groovy value. Everything that Java keeps in an object with an identity or
/// of variable size is on the [`Heap`].
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs, reason = "named after the Java classes")]
pub enum Value {
    Null,
    Boolean(bool),
    Character(u16),
    Byte(i8),
    Short(i16),
    Integer(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Class(Class),
    Object(Handle),
}

/// Something on the [`Heap`].
#[derive(Debug, Clone)]
pub enum Object {
    /// A `String`.
    String(Text),
    /// A `GString`.
    GString(GString),
    /// A `BigInteger`.
    BigInteger(BigInt),
    /// A `BigDecimal`.
    BigDecimal(BigDecimal),
}

/// A string with embedded values. There is one more text than there are
/// values.
#[derive(Debug, Clone)]
pub struct GString {
    /// The literal parts.
    pub texts: Rc<[Text]>,
    /// The embedded values.
    pub values: Vec<Value>,
}

impl Object {
    /// The values this object keeps alive.
    pub(crate) fn references(&self) -> &[Value] {
        match self {
            Self::GString(string) => &string.values,
            Self::String(_) | Self::BigInteger(_) | Self::BigDecimal(_) => &[],
        }
    }

    /// Roughly how many bytes the object uses besides its slot.
    pub(crate) fn size(&self) -> usize {
        match self {
            Self::String(text) => text.len(),
            Self::GString(string) => string.values.len() * size_of::<Value>(),
            Self::BigInteger(n) => n.bits() as usize / 8,
            Self::BigDecimal(n) => n.unscaled().bits() as usize / 8,
        }
    }
}

impl Value {
    /// The class of the value, or `None` for `null`.
    pub fn class(self, heap: &Heap) -> Option<Class> {
        Some(match self {
            Self::Null => return None,
            Self::Boolean(_) => Class::Boolean,
            Self::Character(_) => Class::Character,
            Self::Byte(_) => Class::Byte,
            Self::Short(_) => Class::Short,
            Self::Integer(_) => Class::Integer,
            Self::Long(_) => Class::Long,
            Self::Float(_) => Class::Float,
            Self::Double(_) => Class::Double,
            Self::Class(_) => Class::Class,
            Self::Object(handle) => match heap.get(handle) {
                Object::String(_) => Class::String,
                Object::GString(_) => Class::GStringImpl,
                Object::BigInteger(_) => Class::BigInteger,
                Object::BigDecimal(_) => Class::BigDecimal,
            },
        })
    }

    /// The text of a `String`, but not of a `GString`.
    pub fn as_string(self, heap: &Heap) -> Option<&Text> {
        match self {
            Self::Object(handle) => match heap.get(handle) {
                Object::String(text) => Some(text),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether this is a `String` or a `GString`.
    pub fn is_text(self, heap: &Heap) -> bool {
        matches!(self.class(heap), Some(Class::String | Class::GStringImpl))
    }

    /// What `println` prints.
    pub fn to_text(self, heap: &Heap) -> Text {
        if let Some(text) = self.as_string(heap) {
            return text.clone();
        }
        let mut builder = TextBuilder::new();
        self.write_to(heap, &mut builder);
        builder.finish()
    }

    /// Adds what `println` prints to `out`.
    pub fn write_to(self, heap: &Heap, out: &mut TextBuilder) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Boolean(value) => out.push_str(if value { "true" } else { "false" }),
            Self::Character(unit) => out.push_unit(unit),
            Self::Byte(n) => out.push_str(&n.to_string()),
            Self::Short(n) => out.push_str(&n.to_string()),
            Self::Integer(n) => out.push_str(&n.to_string()),
            Self::Long(n) => out.push_str(&n.to_string()),
            Self::Float(n) => out.push_str(&float_to_string(n)),
            Self::Double(n) => out.push_str(&double_to_string(n)),
            Self::Class(class) => {
                if matches!(class, Class::CharSequence | Class::Comparable) {
                    out.push_str("interface ");
                } else if !class.is_primitive() {
                    out.push_str("class ");
                }
                out.push_str(class.name());
            }
            Self::Object(handle) => match heap.get(handle) {
                Object::String(text) => out.push_text(text),
                Object::GString(string) => {
                    out.push_text(&string.texts[0]);
                    for (value, text) in string.values.iter().zip(&string.texts[1..]) {
                        value.write_to(heap, out);
                        out.push_text(text);
                    }
                }
                Object::BigInteger(n) => out.push_str(&n.to_string()),
                Object::BigDecimal(n) => out.push_str(&n.to_string()),
            },
        }
    }

    /// Whether the value counts as true in a condition.
    pub fn is_true(self, heap: &Heap) -> bool {
        match self {
            Self::Null => false,
            Self::Boolean(value) => value,
            Self::Character(unit) => unit != 0,
            Self::Byte(n) => n != 0,
            Self::Short(n) => n != 0,
            Self::Integer(n) => n != 0,
            Self::Long(n) => n != 0,
            Self::Float(n) => n != 0.0 && !n.is_nan(),
            Self::Double(n) => n != 0.0 && !n.is_nan(),
            Self::Class(_) => true,
            Self::Object(handle) => match heap.get(handle) {
                Object::String(text) => !text.is_empty(),
                Object::GString(_) => !self.to_text(heap).is_empty(),
                Object::BigInteger(n) => *n != BigInt::ZERO,
                Object::BigDecimal(n) => n.signum() != 0,
            },
        }
    }
}
