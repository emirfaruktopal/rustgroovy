//! What Groovy adds to the collections of Java that stay in the JVM.
//!
//! Their own methods run there. The methods of Groovy only read them here, so
//! they work with a copy.

use rustgroovy_runtime::{
    Class, Heap, Host, Object, Value, equal, is_true, items_of, java_equals, library_overloads,
};
use rustgroovy_stdlib::call_method;

use crate::{Interpreter, Result};

/// Methods that only depend on the items.
const READING: &[&str] = &[
    "any",
    "average",
    "collate",
    "collect",
    "collectEntries",
    "collectMany",
    "count",
    "countBy",
    "disjoint",
    "each",
    "eachWithIndex",
    "every",
    "find",
    "findIndexOf",
    "findIndexValues",
    "findLastIndexOf",
    "findResult",
    "findResults",
    "first",
    "getAt",
    "getIndices",
    "groupBy",
    "head",
    "indexed",
    "inject",
    "join",
    "last",
    "max",
    "min",
    "reverseEach",
    "size",
    "sum",
    "toList",
    "toListString",
    "toMapString",
    "toSet",
    "toSorted",
    "withIndex",
];

/// Methods whose result has a class that depends on the collection.
const SIMILAR: &[&str] = &[
    "drop",
    "dropRight",
    "dropWhile",
    "findAll",
    "flatten",
    "grep",
    "init",
    "intersect",
    "minus",
    "multiply",
    "plus",
    "reverse",
    "split",
    "tail",
    "take",
    "takeRight",
    "takeWhile",
    "toUnique",
];

/// The classes for which Groovy does not choose an `ArrayList`,
/// `LinkedHashSet` or `LinkedHashMap` as the similar one.
const SPECIAL: &[&str] = &[
    "java.util.Hashtable",
    "java.util.IdentityHashMap",
    "java.util.LinkedList",
    "java.util.Queue",
    "java.util.SortedMap",
    "java.util.SortedSet",
    "java.util.Vector",
    "java.util.WeakHashMap",
    "java.util.concurrent.ConcurrentHashMap",
    "java.util.concurrent.CopyOnWriteArrayList",
    "java.util.concurrent.CopyOnWriteArraySet",
];

fn is_special(class: Class) -> bool {
    SPECIAL.contains(&class.name())
        || class.superclass().is_some_and(is_special)
        || class.interfaces().iter().any(|above| is_special(*above))
}

/// Whether Groovy has a method for all collections of this kind.
pub(crate) fn adds_to_kind(heap: &Heap, kind: Class, name: &str, args: &[Value]) -> bool {
    let known = match kind {
        Class::List => Class::ArrayList,
        Class::Set => Class::LinkedHashSet,
        Class::Map => Class::LinkedHashMap,
        _ => return name == "leftShift" && args.len() == 1,
    };
    library_overloads(known, heap, name, args).is_none_or(|methods| !methods.is_empty())
}

impl Interpreter<'_> {
    /// Calls a method that Groovy adds to a collection of this kind.
    pub(crate) fn call_on_collection(
        &mut self,
        receiver: Value,
        kind: Class,
        name: &str,
        args: &[Value],
    ) -> Result<Value> {
        let is_map = kind == Class::Map;
        let is = |value: Value, class: Class| value.is(&self.state.heap, class);
        match (name, args) {
            ("is" | "with" | "tap" | "asType" | "getProperty", _) => {
                return call_method(self, receiver, name, args);
            }
            ("asBoolean", []) => return is_true(self, receiver).map(Value::Boolean),
            ("equals", [other]) => return equal(self, receiver, *other).map(Value::Boolean),
            ("isCase", [value]) => {
                let found = rustgroovy_runtime::is_case(self, receiver, *value);
                return found.map(Value::Boolean);
            }
            ("getAt", [key]) if is_map => return self.invoke(receiver, "get", &[*key]),
            ("putAt", [key, value]) if is_map => {
                self.invoke(receiver, "put", &[*key, *value])?;
                return Ok(*value);
            }
            ("leftShift", [item]) if !is_map || is(*item, Class::Map) => {
                let add = if is_map { "putAll" } else { "add" };
                self.invoke(receiver, add, &[*item])?;
                return Ok(receiver);
            }
            ("getAt" | "putAt", [Value::Integer(index @ 0..), value @ ..])
                if kind == Class::List =>
            {
                let size = self.invoke(receiver, "size", &[])?;
                let is_inside = matches!(size, Value::Integer(size) if *index < size);
                match value {
                    [] if !is_inside => return Ok(Value::Null),
                    [] => return self.invoke(receiver, "get", &[Value::Integer(*index)]),
                    [value] if is_inside => {
                        self.invoke(receiver, "set", &[Value::Integer(*index), *value])?;
                        return Ok(Value::Null);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        let class = receiver.class(&self.state.heap).unwrap_or(Class::Object);
        let depends = SIMILAR.contains(&name)
            || (is_map && matches!(name, "collectEntries" | "groupBy" | "sort"));
        let reads = READING.contains(&name) || depends || (name == "sort" && kind != Class::List);
        if !reads || (depends && is_special(class)) {
            let class = class.name();
            return self.refuse(&format!("the method {class}.{name}() of Groovy"));
        }
        // Groovy has other methods for lists, sets and maps than for these.
        let copy = match kind {
            Class::Collection => receiver,
            _ => self.copy_java(receiver)?,
        };
        let before = self.kept_copy(receiver)?;
        let result = call_method(self, copy, name, args)?;
        let calls = |arg: &Value| arg.as_closure(&self.state.heap).is_some();
        if args.iter().any(calls) {
            self.keep(result);
            let after = self.kept_copy(receiver)?;
            let mut is_same = before.len() == after.len();
            for (old, new) in before.into_iter().zip(after) {
                is_same = is_same && self.is_same_item(old, new)?;
            }
            if !is_same {
                return self.refuse("changing a collection of Java while Groovy goes through it");
            }
        }
        Ok(if result == copy { receiver } else { result })
    }

    fn kept_copy(&mut self, collection: Value) -> Result<Vec<Value>> {
        let items = items_of(self, collection)?;
        items.iter().for_each(|item| self.keep(*item));
        Ok(items)
    }

    /// Whether two copies of a collection have the same object in a place.
    /// Strings and numbers are copied each time.
    fn is_same_item(&mut self, old: Value, new: Value) -> Result<bool> {
        if let (Some(Object::Entry(old)), Some(Object::Entry(new))) =
            (self.state.heap.object(old), self.state.heap.object(new))
        {
            let (keys, values) = ((old.key, new.key), (old.value, new.value));
            return Ok(self.is_same_item(keys.0, keys.1)? && self.is_same_item(values.0, values.1)?);
        }
        let is_copied = matches!(
            self.state.heap.object(old),
            None | Some(Object::String(_) | Object::BigInteger(_) | Object::BigDecimal(_))
        );
        // Some maps make a new entry each time.
        let is_entry = old.is(&self.state.heap, Class::Entry);
        Ok(old == new || ((is_copied || is_entry) && java_equals(self, old, new)?))
    }
}
