use std::rc::Rc;

use num_bigint::BigInt;
use rustgroovy_regex::Regex;

use crate::{BigDecimal, BitSet, Class, Cursor, Handle, Heap, Table, Text, TextBuilder, Time};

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
    /// The script that runs.
    Script,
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
    /// An `ArrayList`.
    List(List),
    /// What `list.subList(from, to)` returns.
    SubList(SubList),
    /// A `BitSet`.
    BitSet(BitSet),
    /// A map.
    Map(Map),
    /// What `map.withDefault { ... }` returns.
    MapWithDefault {
        /// The map with the entries.
        map: Value,
        /// The closure that computes missing values.
        default: Value,
    },
    /// A set.
    Set(Set),
    /// The keys, values or entries of a map.
    View(View),
    /// An entry of a map.
    Entry(Entry),
    /// A range.
    Range(Range),
    /// An array of objects.
    Array(Array),
    /// A `StringBuffer` or `StringBuilder`.
    Buffer(Buffer),
    /// A `Pattern`.
    Pattern(Rc<Regex>),
    /// A `Matcher`.
    Matcher(Box<Matcher>),
    /// A `File`, by its path.
    File(Rc<str>),
    /// What `file.withWriter` gives its closure: the path of the file, or
    /// `None` once it is closed.
    Writer(Option<Rc<str>>),
    /// An object of `groovy.json`.
    Json(Json),
    /// A value of `java.time`.
    Time(Time),
    /// A closure.
    Closure(Box<Closure>),
    /// What `iterator()` returns.
    Iterator(Cursor),
    /// An object of a class that the script or a library defines.
    Instance(Box<Instance>),
    /// A local variable that closures share with the code around them.
    Variable(Value),
    /// `target.metaClass`, or `target.metaClass.static` if `is_static`.
    MetaClass {
        /// A class or an object of the script.
        target: Value,
        /// Whether what is added to it belongs to the class.
        is_static: bool,
    },
}

/// An object of a class that the script or a library defines.
#[derive(Debug, Clone)]
pub struct Instance {
    /// Its class.
    pub class: Class,
    /// The fields, those of the highest class first. Exceptions start with
    /// their message and cause, enum constants with their name and number.
    pub fields: Vec<Value>,
    /// The local variables that an anonymous class shares with the code around
    /// it.
    pub captured: Rc<[Value]>,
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

/// An `ArrayList` or a list that cannot change.
#[derive(Debug, Clone)]
pub struct List {
    /// `ArrayList`, `Tuple2` or `UnmodifiableList`.
    pub class: Class,
    /// The items.
    pub items: Vec<Value>,
    /// Counts how often items were added or removed.
    pub changes: u32,
}

/// A part of an `ArrayList`, which shares its items.
#[derive(Debug, Clone, Copy)]
pub struct SubList {
    /// The `ArrayList` with the items.
    pub list: Value,
    /// The part that this is a part of.
    pub parent: Option<Value>,
    /// The place of the first item in the `ArrayList`.
    pub from: usize,
    /// The number of items.
    pub len: usize,
    /// The changes of the `ArrayList` that this part knows about. After any
    /// other change, Java refuses to use it.
    pub changes: u32,
}

/// A map.
#[derive(Debug, Clone)]
pub struct Map {
    /// Which kind of map this is.
    pub class: Class,
    /// The entries.
    pub table: Table,
}

/// A set.
#[derive(Debug, Clone)]
pub struct Set {
    /// Which kind of set this is.
    pub class: Class,
    /// The items as keys.
    pub table: Table,
}

/// A part of a map that changes together with it.
#[derive(Debug, Clone, Copy)]
pub struct View {
    /// The map.
    pub map: Value,
    /// `KeySet`, `Values` or `EntrySet`.
    pub class: Class,
}

/// An entry of a map.
#[derive(Debug, Clone, Copy)]
pub struct Entry {
    /// The map.
    pub map: Value,
    /// Finds the entry in the map.
    pub id: u64,
    /// The key.
    pub key: Value,
    /// The value, for the time after the entry is removed from the map.
    pub value: Value,
}

/// A range.
#[derive(Debug, Clone)]
pub struct Range {
    /// `IntRange`, `NumberRange`, `ObjectRange` or `EmptyRange`.
    pub class: Class,
    /// The first bound as written.
    pub from: Value,
    /// The second bound as written.
    pub to: Value,
    /// Whether the first bound is left out.
    pub exclude_from: bool,
    /// Whether the second bound is left out.
    pub exclude_to: bool,
    /// The items, except for an `IntRange`, which computes them.
    pub items: Vec<Value>,
}

impl Range {
    /// The first and last item of an `IntRange`, and whether it counts down.
    /// Without items the first one is above the last one.
    pub fn integers(&self) -> Option<(i32, i32, bool)> {
        let (Value::Integer(from), Value::Integer(to), Class::IntRange) =
            (self.from, self.to, self.class)
        else {
            return None;
        };
        let (skip_from, skip_to) = (i32::from(self.exclude_from), i32::from(self.exclude_to));
        Some(if from <= to {
            (
                from.wrapping_add(skip_from),
                to.wrapping_sub(skip_to),
                false,
            )
        } else {
            (to.wrapping_add(skip_to), from.wrapping_sub(skip_from), true)
        })
    }

    /// The number of items.
    pub fn len(&self) -> usize {
        match self.integers() {
            Some((low, high, _)) => {
                usize::try_from(i64::from(high) - i64::from(low) + 1).unwrap_or(0)
            }
            None => self.items.len(),
        }
    }

    /// Whether there are no items.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// An item.
    pub fn get(&self, index: usize) -> Option<Value> {
        if index >= self.len() {
            return None;
        }
        match self.integers() {
            Some((_, high, true)) => Some(Value::Integer(high - index as i32)),
            Some((low, ..)) => Some(Value::Integer(low + index as i32)),
            None => self.items.get(index).copied(),
        }
    }
}

/// An array of objects.
#[derive(Debug, Clone)]
pub struct Array {
    /// One of the classes that have an `element`.
    pub class: Class,
    /// The items.
    pub items: Vec<Value>,
}

/// A string that can change.
#[derive(Debug, Clone)]
pub struct Buffer {
    /// `StringBuffer` or `StringBuilder`.
    pub class: Class,
    /// The text.
    pub text: TextBuilder,
}

/// A `Matcher`.
#[derive(Debug, Clone)]
pub struct Matcher {
    /// The pattern.
    pub pattern: Rc<Regex>,
    /// The text that is searched.
    pub text: Text,
    /// The last match: the start and end of each group.
    pub groups: Option<Vec<Option<(usize, usize)>>>,
    /// Where the next search starts, or `None` after the last match.
    pub next: Option<usize>,
    /// Where the last match ended.
    pub last: usize,
}

/// A closure.
#[derive(Debug, Clone)]
pub struct Closure {
    /// What it does.
    pub kind: ClosureKind,
    /// The closure or script around it.
    pub owner: Value,
    /// What `this` is in its code.
    pub this: Value,
    /// Where else names are looked up.
    pub delegate: Value,
    /// Where names are looked up first.
    pub strategy: i32,
    /// How many arguments it accepts at most.
    pub max_params: usize,
}

/// What a closure does.
#[derive(Debug, Clone)]
pub enum ClosureKind {
    /// Runs code of the script.
    Code {
        /// The code in the list of all closures.
        index: usize,
        /// The variables that it shares with the code around it.
        captured: Rc<[Value]>,
    },
    /// Calls another closure with more arguments.
    Curried {
        /// The other closure.
        closure: Value,
        /// The additional arguments.
        args: Vec<Value>,
        /// Where they are inserted. Counts from the end if it is negative.
        at: i32,
    },
    /// Calls two closures one after the other.
    Composed(Value, Value),
    /// Calls a method.
    Method(Value, Rc<str>),
    /// Remembers the results of another closure in a map.
    Memoized(Value, Value),
    /// Calls another closure until the result is not such a closure.
    Trampoline(Value),
    /// An object of an interface whose abstract methods call another closure.
    Proxy(Class, Value),
}

impl Object {
    /// Adds the values that this object keeps alive to `out`.
    pub(crate) fn references(&self, out: &mut Vec<Value>) {
        match self {
            Self::String(_)
            | Self::BigInteger(_)
            | Self::BigDecimal(_)
            | Self::Buffer(_)
            | Self::Pattern(_)
            | Self::Matcher(_)
            | Self::File(_)
            | Self::Writer(_)
            | Self::Json(Json::Slurper)
            | Self::BitSet(_)
            | Self::Time(_) => {}
            Self::Json(Json::Builder(content, generator)) => out.extend([*content, *generator]),
            Self::Json(Json::Delegate(content)) => out.push(*content),
            Self::Json(Json::Options(options) | Json::Generator(options)) => {
                out.extend(options.converters.iter().map(|(_, closure)| *closure));
            }
            Self::GString(string) => out.extend(&string.values),
            Self::List(list) => out.extend(&list.items),
            Self::SubList(part) => {
                out.push(part.list);
                out.extend(part.parent);
            }
            Self::Array(array) => out.extend(&array.items),
            Self::Map(map) => out.extend(map.table.values()),
            Self::Set(set) => out.extend(set.table.values()),
            Self::MapWithDefault { map, default } => out.extend([*map, *default]),
            Self::View(view) => out.push(view.map),
            Self::Entry(entry) => out.extend([entry.map, entry.key, entry.value]),
            Self::Range(range) => {
                out.extend([range.from, range.to]);
                out.extend(&range.items);
            }
            Self::Variable(value) | Self::MetaClass { target: value, .. } => out.push(*value),
            Self::Iterator(cursor) => cursor.trace(out),
            Self::Instance(instance) => {
                out.extend(&instance.fields);
                out.extend(instance.captured.iter());
            }
            Self::Closure(closure) => {
                out.extend([closure.owner, closure.this, closure.delegate]);
                match &closure.kind {
                    ClosureKind::Code { captured, .. } => out.extend(captured.iter()),
                    ClosureKind::Curried { closure, args, .. } => {
                        out.push(*closure);
                        out.extend(args);
                    }
                    ClosureKind::Composed(a, b) | ClosureKind::Memoized(a, b) => {
                        out.extend([*a, *b]);
                    }
                    ClosureKind::Method(value, _)
                    | ClosureKind::Trampoline(value)
                    | ClosureKind::Proxy(_, value) => {
                        out.push(*value);
                    }
                }
            }
        }
    }

    /// Roughly how many bytes the object uses besides its slot.
    pub(crate) fn size(&self) -> usize {
        match self {
            Self::String(text) => text.len(),
            Self::GString(string) => size_of_val(&string.values[..]),
            Self::BigInteger(n) => n.bits() as usize / 8,
            Self::BigDecimal(n) => n.unscaled().bits() as usize / 8,
            Self::List(list) => size_of_val(&list.items[..]),
            Self::Array(array) => size_of_val(&array.items[..]),
            Self::Range(range) => size_of_val(&range.items[..]),
            Self::Map(map) => map.table.size(),
            Self::Set(set) => set.table.size(),
            Self::Buffer(buffer) => buffer.text.len(),
            Self::BitSet(bits) => bits.size() / 8,
            Self::File(path) => path.len(),
            Self::Writer(path) => path.as_ref().map_or(0, |path| path.len()),
            Self::Matcher(matcher) => size_of::<Matcher>() + matcher.text.len(),
            Self::Closure(_) => size_of::<Closure>(),
            Self::Instance(instance) => size_of::<Instance>() + size_of_val(&instance.fields[..]),
            Self::SubList(_)
            | Self::MapWithDefault { .. }
            | Self::View(_)
            | Self::Entry(_)
            | Self::Pattern(_)
            | Self::Json(_)
            | Self::Time(_)
            | Self::Iterator(_)
            | Self::Variable(_)
            | Self::MetaClass { .. } => 0,
        }
    }
}

/// The class of a view or entry, which depends on the class of its map.
fn class_in(part: Class, map: Option<Class>) -> Class {
    match (part, map) {
        (Class::KeySet, Some(Class::HashMap)) => Class::HashKeySet,
        (Class::Values, Some(Class::HashMap)) => Class::HashValues,
        (Class::EntrySet, Some(Class::HashMap)) => Class::HashEntrySet,
        (Class::MapEntry, Some(Class::HashMap)) => Class::HashNode,
        (Class::KeySet, Some(Class::TreeMap)) => Class::TreeKeySet,
        (Class::Values, Some(Class::TreeMap)) => Class::TreeValues,
        (Class::EntrySet, Some(Class::TreeMap)) => Class::TreeEntrySet,
        (Class::MapEntry, Some(Class::TreeMap)) => Class::TreeEntry,
        _ => part,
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
            Self::Script => Class::Script,
            Self::Object(handle) => match heap.get(handle) {
                Object::String(_) => Class::String,
                Object::GString(_) => Class::GStringImpl,
                Object::BigInteger(_) => Class::BigInteger,
                Object::BigDecimal(_) => Class::BigDecimal,
                Object::List(list) => list.class,
                Object::SubList(_) => Class::SubList,
                Object::Map(map) => map.class,
                Object::MapWithDefault { .. } => Class::MapWithDefault,
                Object::Set(set) => set.class,
                Object::View(view) => class_in(view.class, view.map.class(heap)),
                Object::Entry(entry) => class_in(Class::MapEntry, entry.map.class(heap)),
                Object::Range(range) => range.class,
                Object::Array(array) => array.class,
                Object::Buffer(buffer) => buffer.class,
                Object::Pattern(_) => Class::Pattern,
                Object::Matcher(_) => Class::Matcher,
                Object::BitSet(_) => Class::BitSet,
                Object::File(_) => Class::File,
                Object::Writer(_) => Class::BufferedWriter,
                Object::Json(Json::Slurper) => Class::JsonSlurper,
                Object::Json(Json::Builder(..)) => Class::JsonBuilder,
                Object::Json(Json::Delegate(_)) => Class::JsonDelegate,
                Object::Json(Json::Options(_)) => Class::JsonOptions,
                Object::Json(Json::Generator(_)) => Class::DefaultJsonGenerator,
                Object::Time(time) => time.class(),
                // The interpreter refuses to call methods of a metaclass, so
                // its own class does not show.
                Object::MetaClass { .. } => Class::Object,
                Object::Closure(closure) => match closure.kind {
                    ClosureKind::Proxy(class, _) => class,
                    _ => Class::Closure,
                },
                Object::Instance(instance) => instance.class,
                Object::Iterator(_) => Class::iterator(),
                Object::Variable(value) => return value.class(heap),
            },
        })
    }

    /// Whether the value is of this class or one below it.
    pub fn is(self, heap: &Heap, class: Class) -> bool {
        self.class(heap).is_some_and(|own| own.extends(class))
    }

    /// Whether the value is an array.
    pub fn is_array(self, heap: &Heap) -> bool {
        matches!(heap.object(self), Some(Object::Array(_)))
    }

    /// The text of a `String`, but not of a `GString`.
    pub fn as_string(self, heap: &Heap) -> Option<&Text> {
        match heap.object(self) {
            Some(Object::String(text)) => Some(text),
            _ => None,
        }
    }

    /// The interface and closure of an object that was made from a closure.
    pub fn as_proxy(self, heap: &Heap) -> Option<(Class, Value)> {
        match self.as_closure(heap)?.kind {
            ClosureKind::Proxy(class, closure) => Some((class, closure)),
            _ => None,
        }
    }

    /// The closure behind a value.
    pub fn as_closure(self, heap: &Heap) -> Option<&Closure> {
        match heap.object(self) {
            Some(Object::Closure(closure)) => Some(closure),
            _ => None,
        }
    }

    /// The object behind a value whose class the script or a library defines.
    pub fn as_instance(self, heap: &Heap) -> Option<&Instance> {
        match heap.object(self) {
            Some(Object::Instance(instance)) => Some(instance),
            _ => None,
        }
    }

    /// Whether this is a `String` or a `GString`.
    pub fn is_text(self, heap: &Heap) -> bool {
        matches!(
            heap.object(self),
            Some(Object::String(_) | Object::GString(_))
        )
    }
}

/// An object of `groovy.json`.
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    /// A `JsonSlurper`.
    Slurper,
    /// A `JsonBuilder`, what it built, and its `JsonGenerator` or null.
    Builder(Value, Value),
    /// What a closure of a `JsonBuilder` adds to, a `LinkedHashMap`.
    Delegate(Value),
    /// A `JsonGenerator.Options`.
    Options(Rc<JsonOptions>),
    /// A `JsonGenerator` with these options.
    Generator(Rc<JsonOptions>),
}

/// How a `JsonGenerator` writes values.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct JsonOptions {
    /// Whether to leave out what is null.
    pub exclude_nulls: bool,
    /// Whether to write characters outside ASCII as they are.
    pub disable_unicode_escaping: bool,
    /// The closures that convert values of a class, the first one first.
    pub converters: Vec<(Class, Value)>,
    /// The properties and keys of maps to leave out.
    pub excluded_names: Vec<Text>,
    /// The classes whose values to leave out.
    pub excluded_types: Vec<Class>,
}
