use std::sync::LazyLock;

use crate::definition::{self, ClassKind, Definition};

/// The classes that values can have or be converted to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
    /// What `list.subList(from, to)` returns.
    SubList,
    /// An item of `list.withIndex()`.
    Tuple2,
    /// The groups of a match.
    GroupList,
    /// What `list.asImmutable()` returns.
    UnmodifiableList,
    /// What `Arrays.asList` returns, such as the arguments of a call in a
    /// JSON builder.
    ArraysList,
    LinkedHashMap,
    HashMap,
    TreeMap,
    /// What `asImmutable` makes of a map.
    UnmodifiableMap,
    MapWithDefault,
    LinkedHashSet,
    HashSet,
    /// Parts of the keys of a `TreeMap`. Scripts get the class of Java by this
    /// name, because this one has only a part of its methods.
    TreeSet,
    /// What `map.keySet()` returns.
    KeySet,
    /// What `map.values()` returns.
    Values,
    /// What `map.entrySet()` returns.
    EntrySet,
    MapEntry,
    /// The same four of a `HashMap`.
    HashKeySet,
    HashValues,
    HashEntrySet,
    HashNode,
    /// The same four of a `TreeMap`.
    TreeKeySet,
    TreeValues,
    TreeEntrySet,
    TreeEntry,
    IntRange,
    NumberRange,
    ObjectRange,
    EmptyRange,
    ObjectArray,
    StringArray,
    StringBuffer,
    StringBuilder,
    BitSet,
    Pattern,
    Matcher,
    File,
    /// What `file.withWriter` gives its closure.
    BufferedWriter,
    JsonSlurper,
    JsonOutput,
    JsonBuilder,
    /// The delegate of the closures that build JSON.
    JsonDelegate,
    JsonGenerator,
    /// The nested class `Options` of `JsonGenerator`.
    JsonOptions,
    /// What `build()` of these options creates.
    DefaultJsonGenerator,
    /// What `JsonSlurper` makes of a JSON object.
    LazyMap,
    LocalDate,
    LocalTime,
    LocalDateTime,
    Duration,
    Period,
    DayOfWeek,
    Month,
    ChronoUnit,
    RoundingMode,
    Locale,
    System,
    DateTimeFormatter,
    /// The class `java.util.Date`.
    Date,
    TimeZone,
    /// What `TimeZone.getTimeZone(id)` returns.
    ZoneInfo,
    DateFormat,
    SimpleDateFormat,
    Calendar,
    GregorianCalendar,
    Instant,
    ZoneId,
    /// What `ZoneId.of(id)` returns for a region.
    ZoneRegion,
    ZoneOffset,
    ZonedDateTime,
    OffsetDateTime,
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
    /// An exception or interface of a library, or a class of a script.
    Defined(&'static Definition),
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
        Self::BitSet,
        Self::Pattern,
        Self::Matcher,
        Self::File,
        Self::BufferedWriter,
        Self::JsonSlurper,
        Self::JsonOutput,
        Self::JsonBuilder,
        Self::JsonDelegate,
        Self::JsonGenerator,
        Self::JsonOptions,
        Self::DefaultJsonGenerator,
        Self::LazyMap,
        Self::LocalDate,
        Self::LocalTime,
        Self::LocalDateTime,
        Self::Duration,
        Self::Period,
        Self::DayOfWeek,
        Self::Month,
        Self::ChronoUnit,
        Self::RoundingMode,
        Self::Locale,
        Self::System,
        Self::DateTimeFormatter,
        Self::Date,
        Self::TimeZone,
        Self::ZoneInfo,
        Self::DateFormat,
        Self::SimpleDateFormat,
        Self::Calendar,
        Self::GregorianCalendar,
        Self::Instant,
        Self::ZoneId,
        Self::ZoneRegion,
        Self::ZoneOffset,
        Self::ZonedDateTime,
        Self::OffsetDateTime,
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
            Self::SubList => "java.util.ArrayList$SubList",
            Self::Tuple2 => "groovy.lang.Tuple2",
            Self::GroupList => "org.codehaus.groovy.runtime.StringGroovyMethods$GroupList",
            Self::UnmodifiableList => "java.util.Collections$UnmodifiableRandomAccessList",
            Self::ArraysList => "java.util.Arrays$ArrayList",
            Self::LinkedHashMap => "java.util.LinkedHashMap",
            Self::HashMap => "java.util.HashMap",
            Self::TreeMap => "java.util.TreeMap",
            Self::UnmodifiableMap => "java.util.Collections$UnmodifiableMap",
            Self::MapWithDefault => "groovy.lang.MapWithDefault",
            Self::LinkedHashSet => "java.util.LinkedHashSet",
            Self::HashSet => "java.util.HashSet",
            Self::TreeSet => "java.util.TreeSet",
            Self::KeySet => "java.util.LinkedHashMap$LinkedKeySet",
            Self::Values => "java.util.LinkedHashMap$LinkedValues",
            Self::EntrySet => "java.util.LinkedHashMap$LinkedEntrySet",
            Self::MapEntry => "java.util.LinkedHashMap$Entry",
            Self::HashKeySet => "java.util.HashMap$KeySet",
            Self::HashValues => "java.util.HashMap$Values",
            Self::HashEntrySet => "java.util.HashMap$EntrySet",
            Self::HashNode => "java.util.HashMap$Node",
            Self::TreeKeySet => "java.util.TreeMap$KeySet",
            Self::TreeValues => "java.util.TreeMap$Values",
            Self::TreeEntrySet => "java.util.TreeMap$EntrySet",
            Self::TreeEntry => "java.util.TreeMap$Entry",
            Self::IntRange => "groovy.lang.IntRange",
            Self::NumberRange => "groovy.lang.NumberRange",
            Self::ObjectRange => "groovy.lang.ObjectRange",
            Self::EmptyRange => "groovy.lang.EmptyRange",
            Self::ObjectArray => "[Ljava.lang.Object;",
            Self::StringArray => "[Ljava.lang.String;",
            Self::StringBuffer => "java.lang.StringBuffer",
            Self::StringBuilder => "java.lang.StringBuilder",
            Self::BitSet => "java.util.BitSet",
            Self::Pattern => "java.util.regex.Pattern",
            Self::Matcher => "java.util.regex.Matcher",
            Self::File => "java.io.File",
            Self::BufferedWriter => "java.io.BufferedWriter",
            Self::JsonSlurper => "groovy.json.JsonSlurper",
            Self::JsonOutput => "groovy.json.JsonOutput",
            Self::JsonBuilder => "groovy.json.JsonBuilder",
            Self::JsonDelegate => "groovy.json.JsonDelegate",
            Self::JsonGenerator => "groovy.json.JsonGenerator",
            Self::JsonOptions => "groovy.json.JsonGenerator$Options",
            Self::DefaultJsonGenerator => "groovy.json.DefaultJsonGenerator",
            Self::LazyMap => "org.apache.groovy.json.internal.LazyMap",
            Self::LocalDate => "java.time.LocalDate",
            Self::LocalTime => "java.time.LocalTime",
            Self::LocalDateTime => "java.time.LocalDateTime",
            Self::Duration => "java.time.Duration",
            Self::Period => "java.time.Period",
            Self::DayOfWeek => "java.time.DayOfWeek",
            Self::Month => "java.time.Month",
            Self::ChronoUnit => "java.time.temporal.ChronoUnit",
            Self::RoundingMode => "java.math.RoundingMode",
            Self::Locale => "java.util.Locale",
            Self::System => "java.lang.System",
            Self::DateTimeFormatter => "java.time.format.DateTimeFormatter",
            Self::Date => "java.util.Date",
            Self::TimeZone => "java.util.TimeZone",
            Self::ZoneInfo => "sun.util.calendar.ZoneInfo",
            Self::DateFormat => "java.text.DateFormat",
            Self::SimpleDateFormat => "java.text.SimpleDateFormat",
            Self::Calendar => "java.util.Calendar",
            Self::GregorianCalendar => "java.util.GregorianCalendar",
            Self::Instant => "java.time.Instant",
            Self::ZoneId => "java.time.ZoneId",
            Self::ZoneRegion => "java.time.ZoneRegion",
            Self::ZoneOffset => "java.time.ZoneOffset",
            Self::ZonedDateTime => "java.time.ZonedDateTime",
            Self::OffsetDateTime => "java.time.OffsetDateTime",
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
            Self::Defined(definition) => &definition.name,
        }
    }

    pub fn simple_name(self) -> &'static str {
        match self {
            Self::ObjectArray => "Object[]",
            Self::StringArray => "String[]",
            Self::Defined(definition) => &definition.simple_name,
            _ => {
                let name = self.name();
                name.rfind(['.', '$']).map_or(name, |at| &name[at + 1..])
            }
        }
    }

    /// Finds a class by the name a script can use without an import.
    pub fn find(name: &str) -> Option<Self> {
        let mut built_in = Self::ALL.iter().copied();
        let found = built_in.find(|class| match class {
            // These need an import.
            Self::RoundingMode
            | Self::ZoneInfo
            | Self::DateFormat
            | Self::SimpleDateFormat
            | Self::Pattern
            | Self::Matcher
            | Self::JsonSlurper
            | Self::JsonOutput
            | Self::JsonBuilder
            | Self::JsonDelegate
            | Self::JsonGenerator
            | Self::DefaultJsonGenerator
            | Self::LazyMap => class.name() == name,
            _ if class.is_time() => class.name() == name,
            Self::JsonOptions => name == "groovy.json.JsonGenerator.Options",
            Self::Entry => matches!(name, "Map.Entry" | "java.util.Map.Entry"),
            _ => class.name() == name || class.simple_name() == name,
        });
        found.or_else(|| definition::find(name))
    }

    /// Finds a class by its name in Java, such as `java.util.Map$Entry`.
    pub fn named(name: &str) -> Option<Self> {
        let mut built_in = Self::ALL.iter().copied();
        let found = built_in.find(|class| class.name() == name);
        found.or_else(|| definition::named(name))
    }

    /// The interface `java.util.Iterator`.
    pub fn iterator() -> Self {
        static ITERATOR: LazyLock<Class> = LazyLock::new(|| {
            definition::named("java.util.Iterator").expect("classes.txt has this interface")
        });
        *ITERATOR
    }

    /// Whether this is a class of `java.time`.
    pub fn is_time(self) -> bool {
        self.name().starts_with("java.time.") && self.definition().is_none()
    }

    /// Whether scripts that can use Java get this class from there.
    pub fn is_left_to_java(self) -> bool {
        match self {
            Self::Date
            | Self::TimeZone
            | Self::ZoneInfo
            | Self::DateFormat
            | Self::SimpleDateFormat
            | Self::Calendar
            | Self::GregorianCalendar
            | Self::Instant
            | Self::ZoneId
            | Self::ZoneRegion
            | Self::ZoneOffset
            | Self::ZonedDateTime
            | Self::OffsetDateTime => true,
            Self::Defined(definition) => {
                !definition.is_java
                    && matches!(
                        &*definition.name,
                        "java.text.ParseException" | "java.time.zone.ZoneRulesException"
                    )
            }
            _ => false,
        }
    }

    /// The definition of a class that is not built in.
    pub fn definition(self) -> Option<&'static Definition> {
        match self {
            Self::Defined(definition) => Some(definition),
            _ => None,
        }
    }

    /// Whether the class is in a JVM.
    pub fn is_java(self) -> bool {
        self.definition()
            .is_some_and(|definition| definition.is_java)
    }

    /// The number of a class in its script.
    pub fn index(self) -> Option<usize> {
        self.definition().and_then(|definition| definition.index)
    }

    /// Whether values of this class can be thrown.
    pub fn is_throwable(self) -> bool {
        match self {
            Self::Defined(definition) => {
                definition.name == "java.lang.Throwable"
                    || definition.superclass.is_some_and(Self::is_throwable)
            }
            _ => false,
        }
    }

    /// Whether this is an enum, or the class of a constant with a body.
    pub fn is_enum(self) -> bool {
        match self {
            Self::DayOfWeek | Self::Month | Self::ChronoUnit | Self::RoundingMode => true,
            Self::Defined(definition) => {
                definition.kind == ClassKind::Enum
                    || definition.superclass.is_some_and(Self::is_enum)
            }
            _ => false,
        }
    }

    /// The closest class above this one, itself included, that is not part of
    /// a script.
    pub fn library_class(self) -> Self {
        match self.definition() {
            Some(Definition {
                index: Some(_),
                superclass,
                ..
            }) => superclass.map_or(Self::Object, Self::library_class),
            _ => self,
        }
    }

    /// The class of arrays of this class, or `None` for `void`.
    pub fn array_of(self) -> Option<Self> {
        match self {
            Self::Object => Some(Self::ObjectArray),
            Self::String => Some(Self::StringArray),
            _ => definition::array_of(self),
        }
    }

    /// For an array, the class of its items.
    pub fn element(self) -> Option<Self> {
        match self {
            Self::ObjectArray => Some(Self::Object),
            Self::StringArray => Some(Self::String),
            Self::Defined(definition) => definition.element,
            _ => None,
        }
    }

    pub fn is_primitive_array(self) -> bool {
        self.element().is_some_and(Self::is_primitive)
    }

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

    pub fn is_interface(self) -> bool {
        if let Self::Defined(definition) = self {
            return definition.kind == ClassKind::Interface;
        }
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
                | Self::JsonGenerator
        )
    }

    /// Whether values always have a more specific class than this.
    pub fn is_abstract(self) -> bool {
        self.is_interface()
            || matches!(
                self,
                Self::Object
                    | Self::Number
                    | Self::GString
                    | Self::TimeZone
                    | Self::DateFormat
                    | Self::Calendar
                    | Self::ZoneId
            )
            || self
                .definition()
                .is_some_and(|d| d.kind == ClassKind::Abstract)
    }

    /// Whether this is one of the classes that extend `Number`.
    pub fn is_number(self) -> bool {
        self == Self::Number || self.superclass() == Some(Self::Number)
    }

    /// The closest class above this one that is known here.
    pub fn superclass(self) -> Option<Self> {
        Some(match self {
            Self::Object => return None,
            Self::Defined(definition) => return definition.superclass,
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
            Self::ZoneInfo => Self::TimeZone,
            Self::SimpleDateFormat => Self::DateFormat,
            Self::GregorianCalendar => Self::Calendar,
            Self::ZoneRegion | Self::ZoneOffset => Self::ZoneId,
            Self::LinkedHashMap => Self::HashMap,
            Self::LinkedHashSet => Self::HashSet,
            Self::DayOfWeek | Self::Month | Self::ChronoUnit | Self::RoundingMode => {
                static ENUM: LazyLock<Class> = LazyLock::new(|| {
                    definition::named("java.lang.Enum").expect("classes.txt has this class")
                });
                *ENUM
            }
            _ => Self::Object,
        })
    }

    /// The interfaces that the class itself or the interface names, as far as
    /// they are known here.
    pub fn interfaces(self) -> &'static [Self] {
        match self {
            Self::Defined(definition) => &definition.interfaces,
            Self::Boolean
            | Self::Character
            | Self::Byte
            | Self::Short
            | Self::Integer
            | Self::Long
            | Self::Float
            | Self::Double
            | Self::BigInteger
            | Self::BigDecimal
            | Self::File
            | Self::LocalDate
            | Self::LocalTime
            | Self::LocalDateTime
            | Self::Date
            | Self::Calendar
            | Self::Instant
            | Self::ZoneOffset
            | Self::ZonedDateTime
            | Self::OffsetDateTime
            | Self::Duration
            | Self::DayOfWeek
            | Self::Month
            | Self::ChronoUnit
            | Self::RoundingMode => &[Self::Comparable],
            Self::String | Self::GString | Self::StringBuffer | Self::StringBuilder => {
                &[Self::Comparable, Self::CharSequence]
            }
            Self::Collection => &[Self::Iterable],
            Self::List | Self::Set | Self::Values | Self::HashValues | Self::TreeValues => {
                &[Self::Collection]
            }
            Self::Range
            | Self::ArrayList
            | Self::SubList
            | Self::Tuple2
            | Self::GroupList
            | Self::UnmodifiableList
            | Self::ArraysList => &[Self::List],
            Self::IntRange | Self::NumberRange | Self::ObjectRange | Self::EmptyRange => {
                &[Self::Range]
            }
            Self::HashSet
            | Self::TreeSet
            | Self::KeySet
            | Self::EntrySet
            | Self::HashKeySet
            | Self::HashEntrySet
            | Self::TreeKeySet
            | Self::TreeEntrySet => &[Self::Set],
            Self::HashMap
            | Self::TreeMap
            | Self::UnmodifiableMap
            | Self::MapWithDefault
            | Self::LazyMap => &[Self::Map],
            Self::MapEntry | Self::HashNode | Self::TreeEntry => &[Self::Entry],
            Self::DefaultJsonGenerator => &[Self::JsonGenerator],
            // Not an interface, but an array of strings is an array of objects.
            Self::StringArray => &[Self::ObjectArray],
            Self::BitSet => {
                static ABOVE: LazyLock<Vec<Class>> = LazyLock::new(|| {
                    let names = ["java.lang.Cloneable", "java.io.Serializable"];
                    names.into_iter().filter_map(Class::named).collect()
                });
                &ABOVE
            }
            Self::Closure => {
                static ABOVE: LazyLock<Vec<Class>> = LazyLock::new(|| {
                    let names = [
                        "java.lang.Cloneable",
                        "java.lang.Runnable",
                        "java.util.concurrent.Callable",
                        "java.io.Serializable",
                        "groovy.lang.GroovyObject",
                    ];
                    names.into_iter().filter_map(Class::named).collect()
                });
                &ABOVE
            }
            _ => &[],
        }
    }

    /// If a closure can stand for objects of the class because it only has one
    /// abstract method, how many parameters that has.
    pub fn functional(self) -> Option<usize> {
        match self {
            Self::Comparable => Some(1),
            Self::Iterable => Some(0),
            _ => self.definition()?.functional.get().copied(),
        }
    }

    /// Whether `self` is `other`, or one of its subclasses or implementations.
    pub fn extends(self, other: Self) -> bool {
        if self == other {
            return true;
        }
        match other {
            Self::Object => !self.is_primitive(),
            _ if let Some(element) = other.element() => self.element().is_some_and(|own| {
                own == element
                    || !own.is_primitive() && !element.is_primitive() && own.extends(element)
            }),
            _ => {
                self == Self::TreeSet && other.is_java_tree_set()
                    || self.superclass().is_some_and(|class| class.extends(other))
                    || self.interfaces().iter().any(|i| i.extends(other))
                    || (other.is_serializable() && self.serializable().is_some())
                    || (other.is_cloneable() && self.implements_cloneable())
                    || (other.is_groovy_object() && self.groovy_object().is_some())
            }
        }
    }

    /// Whether this is what a `TreeSet` is in Java and not here.
    fn is_java_tree_set(self) -> bool {
        const NAMES: [&str; 4] = [
            "java.util.TreeSet",
            "java.util.AbstractSet",
            "java.util.NavigableSet",
            "java.util.SortedSet",
        ];
        self.is_java() && NAMES.contains(&self.name())
    }

    fn is_cloneable(self) -> bool {
        matches!(self, Self::Defined(definition) if definition.name == "java.lang.Cloneable")
    }

    fn implements_cloneable(self) -> bool {
        self.element().is_some()
            || matches!(
                self,
                Self::ArrayList
                    | Self::Date
                    | Self::TimeZone
                    | Self::DateFormat
                    | Self::Calendar
                    | Self::HashMap
                    | Self::LinkedHashMap
                    | Self::TreeMap
                    | Self::HashSet
                    | Self::LinkedHashSet
                    | Self::TreeSet
            )
    }

    /// Whether this is `groovy.lang.GroovyObject` itself.
    pub(crate) fn is_groovy_object(self) -> bool {
        matches!(self, Self::Defined(definition) if definition.name == "groovy.lang.GroovyObject")
    }

    /// For a class whose objects are a `GroovyObject`, how many classes and
    /// interfaces up that is.
    pub(crate) fn groovy_object(self) -> Option<u64> {
        match self {
            Self::GString | Self::JsonBuilder | Self::JsonDelegate => Some(2),
            // Every script and closure has a class of its own.
            Self::GStringImpl | Self::Script | Self::Closure => Some(3),
            Self::Defined(definition)
                if definition.index.is_some()
                    && definition.kind != ClassKind::Interface
                    && !definition.is_record =>
            {
                Some(match definition.superclass {
                    Some(above @ Self::Defined(_)) => above.groovy_object().unwrap_or(0) + 1,
                    above => above.and_then(Self::groovy_object).unwrap_or(1),
                })
            }
            _ => None,
        }
    }

    /// Whether Groovy adds `GroovyObject` to the interfaces of a class of the
    /// script, because neither the class nor one above it names it.
    pub fn is_first_groovy_object(self) -> bool {
        self.groovy_object() == Some(1)
            && !self
                .interfaces()
                .iter()
                .any(|above| above.is_groovy_object())
    }

    /// Whether this is `java.io.Serializable` itself.
    pub(crate) fn is_serializable(self) -> bool {
        matches!(self, Self::Defined(definition) if definition.name == "java.io.Serializable")
    }

    /// For a class of Java or Groovy that is `Serializable`, how many classes
    /// and interfaces up that is.
    pub(crate) fn serializable(self) -> Option<u64> {
        Some(match self {
            Self::Boolean
            | Self::Character
            | Self::Number
            | Self::String
            | Self::GString
            | Self::StringBuffer
            | Self::StringBuilder
            | Self::Class
            | Self::ArrayList
            | Self::GroupList
            | Self::ArraysList
            | Self::HashMap
            | Self::TreeMap
            | Self::UnmodifiableMap
            | Self::HashSet
            | Self::TreeSet
            | Self::IntRange
            | Self::NumberRange
            | Self::BitSet
            | Self::Pattern
            | Self::File
            | Self::LocalDate
            | Self::LocalTime
            | Self::LocalDateTime
            | Self::Duration
            | Self::Period
            | Self::Date
            | Self::TimeZone
            | Self::Calendar
            | Self::Instant
            | Self::ZoneId
            | Self::ZoneRegion
            | Self::ZoneOffset
            | Self::ZonedDateTime
            | Self::OffsetDateTime
            | Self::Locale => 1,
            Self::GStringImpl
            | Self::ZoneInfo
            | Self::DateFormat
            | Self::GregorianCalendar
            | Self::Tuple2
            | Self::LinkedHashMap
            | Self::LinkedHashSet
            | Self::DayOfWeek
            | Self::Month
            | Self::ChronoUnit
            | Self::RoundingMode
            | Self::Closure => 2,
            Self::UnmodifiableList | Self::SimpleDateFormat => 3,
            _ if self.superclass() == Some(Self::Number) => 2,
            _ if self.element().is_some() => 1,
            _ => return None,
        })
    }
}
