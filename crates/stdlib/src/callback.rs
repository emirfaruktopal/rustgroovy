//! Calling the closures that methods receive.

use rustgroovy_runtime::{Class, Cursor, Host, Object, Result, Value, cast, is_true, items_of};

/// Goes through the items of a value and passes them to a closure. Closures
/// with two parameters receive the key and value of a map entry.
pub(crate) struct Each {
    cursor: Cursor,
    /// Whether the items are entries of a map.
    pub(crate) entries: bool,
    closure: Value,
    /// Whether the closure gets the key and value of an entry.
    pub(crate) split: bool,
}

impl Each {
    pub(crate) fn new(host: &mut dyn Host, receiver: Value, closure: Value) -> Result<Self> {
        let cursor = match receiver.is_text(host.heap()) {
            true => Cursor::of_text(rustgroovy_runtime::to_text(host, receiver)?),
            false => Cursor::new(host, receiver)?,
        };
        let entries = receiver.is(host.heap(), Class::Map);
        Ok(Self {
            cursor,
            entries,
            closure,
            split: entries && max_params(host, closure) == 2,
        })
    }

    pub(crate) fn next(&mut self, host: &mut dyn Host) -> Result<Option<Value>> {
        self.cursor.next(host)
    }

    /// Calls the closure with an item, which is kept.
    pub(crate) fn call(&self, host: &mut dyn Host, item: Value) -> Result<Value> {
        host.keep(item);
        if self.split {
            let (key, value) = entry_parts(host, item);
            return host.call(self.closure, &[key, value]);
        }
        host.call(self.closure, &[item])
    }

    /// The next item and what the closure returns for it.
    pub(crate) fn step(&mut self, host: &mut dyn Host) -> Result<Option<(Value, Value)>> {
        let Some(item) = self.next(host)? else {
            return Ok(None);
        };
        let result = self.call(host, item)?;
        Ok(Some((item, result)))
    }

    /// The next item and whether the closure accepts it.
    pub(crate) fn test(&mut self, host: &mut dyn Host) -> Result<Option<(Value, bool)>> {
        let Some((item, result)) = self.step(host)? else {
            return Ok(None);
        };
        Ok(Some((item, is_true(host, result)?)))
    }
}

pub(crate) fn max_params(host: &dyn Host, closure: Value) -> usize {
    closure
        .as_closure(host.heap())
        .map_or(0, |closure| closure.max_params)
}

pub(crate) fn is_closure(host: &dyn Host, value: Value) -> bool {
    value.as_closure(host.heap()).is_some()
}

/// The key and value of a map entry.
pub(crate) fn entry_parts(host: &dyn Host, entry: Value) -> (Value, Value) {
    match host.object(entry) {
        Some(Object::Entry(parts)) => (
            parts.key,
            rustgroovy_runtime::entry_value(host.heap(), entry),
        ),
        _ => (Value::Null, Value::Null),
    }
}

/// The items of a value, all of them kept.
pub(crate) fn kept_items(host: &mut dyn Host, value: Value) -> Result<Vec<Value>> {
    let items = match value.is_text(host.heap()) {
        true => {
            let text = rustgroovy_runtime::to_text(host, value)?;
            let mut cursor = Cursor::of_text(text);
            let mut items = Vec::new();
            while let Some(item) = cursor.next(host)? {
                items.push(item);
            }
            items
        }
        false => items_of(host, value)?,
    };
    items.iter().for_each(|item| host.keep(*item));
    Ok(items)
}

/// What a closure that compares two items returns, as an `int`.
pub(crate) fn order(host: &mut dyn Host, closure: Value, a: Value, b: Value) -> Result<i32> {
    let result = host.call(closure, &[a, b])?;
    match cast(host, result, Class::PrimitiveInt)? {
        Value::Integer(n) => Ok(n),
        _ => host.unsupported("this result of a comparison"),
    }
}
