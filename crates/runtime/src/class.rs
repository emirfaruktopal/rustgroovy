/// The classes that values can have or be converted to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs, reason = "named after the Java classes")]
pub enum Class {
    Object,
    Number,
    CharSequence,
    Comparable,
    Boolean,
    Character,
    Byte,
    Short,
    Integer,
    Long,
    Float,
    Double,
    BigInteger,
    BigDecimal,
    String,
    /// The abstract class `groovy.lang.GString`.
    GString,
    /// What `"${...}"` creates.
    GStringImpl,
    Math,
    Class,
    /// The primitive type `boolean`.
    PrimitiveBoolean,
    PrimitiveChar,
    PrimitiveByte,
    PrimitiveShort,
    PrimitiveInt,
    PrimitiveLong,
    PrimitiveFloat,
    PrimitiveDouble,
}

impl Class {
    const ALL: &[Self] = &[
        Self::Object,
        Self::Number,
        Self::CharSequence,
        Self::Comparable,
        Self::Boolean,
        Self::Character,
        Self::Byte,
        Self::Short,
        Self::Integer,
        Self::Long,
        Self::Float,
        Self::Double,
        Self::BigInteger,
        Self::BigDecimal,
        Self::String,
        Self::GString,
        Self::Math,
        Self::Class,
        Self::PrimitiveBoolean,
        Self::PrimitiveChar,
        Self::PrimitiveByte,
        Self::PrimitiveShort,
        Self::PrimitiveInt,
        Self::PrimitiveLong,
        Self::PrimitiveFloat,
        Self::PrimitiveDouble,
    ];

    /// The full name, such as `java.lang.Integer` or `int`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Object => "java.lang.Object",
            Self::Number => "java.lang.Number",
            Self::CharSequence => "java.lang.CharSequence",
            Self::Comparable => "java.lang.Comparable",
            Self::Boolean => "java.lang.Boolean",
            Self::Character => "java.lang.Character",
            Self::Byte => "java.lang.Byte",
            Self::Short => "java.lang.Short",
            Self::Integer => "java.lang.Integer",
            Self::Long => "java.lang.Long",
            Self::Float => "java.lang.Float",
            Self::Double => "java.lang.Double",
            Self::BigInteger => "java.math.BigInteger",
            Self::BigDecimal => "java.math.BigDecimal",
            Self::String => "java.lang.String",
            Self::GString => "groovy.lang.GString",
            Self::GStringImpl => "org.codehaus.groovy.runtime.GStringImpl",
            Self::Math => "java.lang.Math",
            Self::Class => "java.lang.Class",
            Self::PrimitiveBoolean => "boolean",
            Self::PrimitiveChar => "char",
            Self::PrimitiveByte => "byte",
            Self::PrimitiveShort => "short",
            Self::PrimitiveInt => "int",
            Self::PrimitiveLong => "long",
            Self::PrimitiveFloat => "float",
            Self::PrimitiveDouble => "double",
        }
    }

    /// The name without the package.
    pub fn simple_name(self) -> &'static str {
        let name = self.name();
        name.rfind('.').map_or(name, |dot| &name[dot + 1..])
    }

    /// Finds a class by the name a script can use without an import.
    pub fn find(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|class| class.name() == name || class.simple_name() == name)
    }

    /// Whether this is a primitive type.
    pub fn is_primitive(self) -> bool {
        self.boxed() != self
    }

    /// The class of a value of this type once it is stored as an object.
    pub fn boxed(self) -> Self {
        match self {
            Self::PrimitiveBoolean => Self::Boolean,
            Self::PrimitiveChar => Self::Character,
            Self::PrimitiveByte => Self::Byte,
            Self::PrimitiveShort => Self::Short,
            Self::PrimitiveInt => Self::Integer,
            Self::PrimitiveLong => Self::Long,
            Self::PrimitiveFloat => Self::Float,
            Self::PrimitiveDouble => Self::Double,
            _ => self,
        }
    }

    /// Whether values always have a more specific class than this.
    pub fn is_abstract(self) -> bool {
        matches!(
            self,
            Self::Object | Self::Number | Self::CharSequence | Self::Comparable | Self::GString
        )
    }

    /// Whether this is one of the classes that extend `Number`.
    pub fn is_number(self) -> bool {
        matches!(
            self,
            Self::Number
                | Self::Byte
                | Self::Short
                | Self::Integer
                | Self::Long
                | Self::Float
                | Self::Double
                | Self::BigInteger
                | Self::BigDecimal
        )
    }

    /// Whether `self` is `other`, or one of its subclasses or implementations.
    pub fn extends(self, other: Self) -> bool {
        self == other
            || match other {
                Self::Object => !self.is_primitive(),
                Self::Number => self.is_number(),
                Self::CharSequence => {
                    matches!(self, Self::String | Self::GString | Self::GStringImpl)
                }
                Self::Comparable => {
                    matches!(
                        self,
                        Self::Boolean
                            | Self::Character
                            | Self::String
                            | Self::GString
                            | Self::GStringImpl
                    ) || (self.is_number() && self != Self::Number)
                }
                Self::GString => self == Self::GStringImpl,
                _ => false,
            }
    }
}
