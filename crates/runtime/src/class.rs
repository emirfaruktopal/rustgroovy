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
    Iterable,
    Collection,
    List,
    Set,
    Map,
    /// The interface `Map.Entry`.
    Entry,
    Range,
    ArrayList,
    /// An item of `list.withIndex()`.
    Tuple2,
    /// The groups of a match.
    GroupList,
    /// What `list.asImmutable()` returns.
    UnmodifiableList,
    LinkedHashMap,
    HashMap,
    TreeMap,
    MapWithDefault,
    LinkedHashSet,
    HashSet,
    /// What `map.keySet()` returns.
    KeySet,
    /// What `map.values()` returns.
    Values,
    /// What `map.entrySet()` returns.
    EntrySet,
    /// An entry of a map.
    MapEntry,
    IntRange,
    NumberRange,
    ObjectRange,
    EmptyRange,
    ObjectArray,
    StringArray,
    StringBuffer,
    StringBuilder,
    Pattern,
    Matcher,
    /// Every closure has a subclass of its own in Groovy.
    Closure,
    /// The class of the script that runs.
    Script,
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
        Self::Iterable,
        Self::Collection,
        Self::List,
        Self::Set,
        Self::Map,
        Self::Entry,
        Self::Range,
        Self::ArrayList,
        Self::LinkedHashMap,
        Self::HashMap,
        Self::TreeMap,
        Self::MapWithDefault,
        Self::LinkedHashSet,
        Self::HashSet,
        Self::IntRange,
        Self::NumberRange,
        Self::ObjectRange,
        Self::EmptyRange,
        Self::ObjectArray,
        Self::StringArray,
        Self::StringBuffer,
        Self::StringBuilder,
        Self::Pattern,
        Self::Matcher,
        Self::Closure,
        Self::Script,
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
            Self::Iterable => "java.lang.Iterable",
            Self::Collection => "java.util.Collection",
            Self::List => "java.util.List",
            Self::Set => "java.util.Set",
            Self::Map => "java.util.Map",
            Self::Entry => "java.util.Map$Entry",
            Self::Range => "groovy.lang.Range",
            Self::ArrayList => "java.util.ArrayList",
            Self::Tuple2 => "groovy.lang.Tuple2",
            Self::GroupList => "org.codehaus.groovy.runtime.StringGroovyMethods$GroupList",
            Self::UnmodifiableList => "java.util.Collections$UnmodifiableRandomAccessList",
            Self::LinkedHashMap => "java.util.LinkedHashMap",
            Self::HashMap => "java.util.HashMap",
            Self::TreeMap => "java.util.TreeMap",
            Self::MapWithDefault => "groovy.lang.MapWithDefault",
            Self::LinkedHashSet => "java.util.LinkedHashSet",
            Self::HashSet => "java.util.HashSet",
            Self::KeySet => "java.util.LinkedHashMap$LinkedKeySet",
            Self::Values => "java.util.LinkedHashMap$LinkedValues",
            Self::EntrySet => "java.util.LinkedHashMap$LinkedEntrySet",
            Self::MapEntry => "java.util.LinkedHashMap$Entry",
            Self::IntRange => "groovy.lang.IntRange",
            Self::NumberRange => "groovy.lang.NumberRange",
            Self::ObjectRange => "groovy.lang.ObjectRange",
            Self::EmptyRange => "groovy.lang.EmptyRange",
            Self::ObjectArray => "[Ljava.lang.Object;",
            Self::StringArray => "[Ljava.lang.String;",
            Self::StringBuffer => "java.lang.StringBuffer",
            Self::StringBuilder => "java.lang.StringBuilder",
            Self::Pattern => "java.util.regex.Pattern",
            Self::Matcher => "java.util.regex.Matcher",
            Self::Closure => "groovy.lang.Closure",
            Self::Script => "groovy.lang.Script",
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
        match self {
            Self::ObjectArray => "Object[]",
            Self::StringArray => "String[]",
            _ => {
                let name = self.name();
                name.rfind(['.', '$']).map_or(name, |at| &name[at + 1..])
            }
        }
    }

    /// Finds a class by the name a script can use without an import.
    pub fn find(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|class| match class {
            Self::Pattern | Self::Matcher => class.name() == name,
            Self::Entry => matches!(name, "Map.Entry" | "java.util.Map.Entry"),
            _ => class.name() == name || class.simple_name() == name,
        })
    }

    /// Finds a class by its name in Java, such as `java.util.Map$Entry`.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|class| class.name() == name)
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

    /// Whether this is an interface.
    pub fn is_interface(self) -> bool {
        matches!(
            self,
            Self::CharSequence
                | Self::Comparable
                | Self::Iterable
                | Self::Collection
                | Self::List
                | Self::Set
                | Self::Map
                | Self::Entry
                | Self::Range
        )
    }

    /// Whether values always have a more specific class than this.
    pub fn is_abstract(self) -> bool {
        self.is_interface() || matches!(self, Self::Object | Self::Number | Self::GString)
    }

    /// Whether this is one of the classes that extend `Number`.
    pub fn is_number(self) -> bool {
        self == Self::Number || self.superclass() == Some(Self::Number)
    }

    /// The closest class above this one that is known here.
    fn superclass(self) -> Option<Self> {
        Some(match self {
            Self::Object => return None,
            _ if self.is_primitive() || self.is_interface() => return None,
            Self::Byte
            | Self::Short
            | Self::Integer
            | Self::Long
            | Self::Float
            | Self::Double
            | Self::BigInteger
            | Self::BigDecimal => Self::Number,
            Self::GStringImpl => Self::GString,
            Self::LinkedHashMap => Self::HashMap,
            Self::LinkedHashSet => Self::HashSet,
            _ => Self::Object,
        })
    }

    /// The interfaces that the class itself or the interface names, as far as
    /// they are known here.
    fn interfaces(self) -> &'static [Self] {
        match self {
            Self::Boolean
            | Self::Character
            | Self::Byte
            | Self::Short
            | Self::Integer
            | Self::Long
            | Self::Float
            | Self::Double
            | Self::BigInteger
            | Self::BigDecimal => &[Self::Comparable],
            Self::String | Self::GString | Self::StringBuffer | Self::StringBuilder => {
                &[Self::Comparable, Self::CharSequence]
            }
            Self::Collection => &[Self::Iterable],
            Self::List | Self::Set | Self::Values => &[Self::Collection],
            Self::Range
            | Self::ArrayList
            | Self::Tuple2
            | Self::GroupList
            | Self::UnmodifiableList => &[Self::List],
            Self::IntRange | Self::NumberRange | Self::ObjectRange | Self::EmptyRange => {
                &[Self::Range]
            }
            Self::HashSet | Self::KeySet | Self::EntrySet => &[Self::Set],
            Self::HashMap | Self::TreeMap | Self::MapWithDefault => &[Self::Map],
            Self::MapEntry => &[Self::Entry],
            // Not an interface, but an array of strings is an array of objects.
            Self::StringArray => &[Self::ObjectArray],
            _ => &[],
        }
    }

    /// Whether `self` is `other`, or one of its subclasses or implementations.
    pub fn extends(self, other: Self) -> bool {
        if self == other {
            return true;
        }
        match other {
            Self::Object => !self.is_primitive(),
            _ => {
                self.superclass().is_some_and(|class| class.extends(other))
                    || self.interfaces().iter().any(|i| i.extends(other))
            }
        }
    }
}
