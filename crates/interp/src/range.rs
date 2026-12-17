use rustgroovy_runtime::{Class, Fault, Heap, Result, Text, Value, compare, step};

/// Goes through the items of a range.
pub(crate) struct RangeItems {
    /// The item before the next one, or the first one if `started` is false.
    current: Value,
    last: Value,
    descending: bool,
    exclude_last: bool,
    started: bool,
    done: bool,
}

impl RangeItems {
    pub(crate) fn new(
        heap: &mut Heap,
        from: Value,
        to: Value,
        (exclude_from, exclude_to): (bool, bool),
    ) -> Result<Self> {
        for (value, name) in [(from, "from"), (to, "to")] {
            if value == Value::Null && !exclude_from && !exclude_to {
                return Err(Fault::exception(
                    "java.lang.IllegalArgumentException",
                    format!("Must specify a non-null value for the '{name}' index in a Range"),
                ));
            }
        }
        check_bounds(heap, from, to)?;
        let is_long_text = |value: Value| value.is_text(heap) && value.to_text(heap).len() != 1;
        if exclude_from && exclude_to && is_long_text(from) {
            return Err(Fault::unsupported("ranges between these values"));
        }
        let is_long = [from, to]
            .iter()
            .any(|value| matches!(value, Value::Long(_)));
        let normalize = |value| match value {
            Value::Short(n) => Value::Integer(n.into()),
            Value::Float(n) => Value::Double(n.into()),
            Value::Integer(n) if is_long => Value::Long(n.into()),
            _ => value,
        };
        let (from, to) = (normalize(from), normalize(to));
        let mut items = Self {
            current: from,
            last: to,
            descending: compare(heap, from, to)? > 0,
            exclude_last: exclude_to,
            started: false,
            done: false,
        };
        if exclude_from {
            items.next(heap)?;
        }
        Ok(items)
    }

    /// The next item. The caller keeps the returned items and the bounds alive.
    pub(crate) fn next(&mut self, heap: &mut Heap) -> Result<Option<Value>> {
        if self.done {
            return Ok(None);
        }
        if self.started {
            // Integers would wrap around after the largest one.
            if compare(heap, self.current, self.last)? == 0 {
                self.done = true;
                return Ok(None);
            }
            self.current = step(heap, self.current, !self.descending)?;
        }
        self.started = true;
        let order = compare(heap, self.current, self.last)?;
        let past = if self.descending {
            order < 0
        } else {
            order > 0
        };
        if past || (order == 0 && self.exclude_last) {
            self.done = true;
            return Ok(None);
        }
        Ok(Some(self.current))
    }
}

/// Refuses ranges whose items depend on more than a comparison.
fn check_bounds(heap: &Heap, from: Value, to: Value) -> Result<()> {
    let class = |value: Value| value.class(heap);
    let is_number = |value| class(value).is_some_and(Class::is_number);
    let simple = if from.is_text(heap) && to.is_text(heap) {
        // Only the last character changes.
        let (from, to) = (from.to_text(heap), to.to_text(heap));
        let prefix = |text: &Text| text.slice(0, text.len().saturating_sub(1));
        !from.is_empty() && from.len() == to.len() && prefix(&from) == prefix(&to)
    } else if let (Value::Character(_), Value::Character(_)) = (from, to) {
        true
    } else {
        is_number(from) && is_number(to)
    };
    if simple {
        Ok(())
    } else {
        Err(Fault::unsupported("ranges between these values"))
    }
}
