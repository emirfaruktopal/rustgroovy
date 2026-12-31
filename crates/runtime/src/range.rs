use crate::{
    Class, Fault, Host, Object, Range, Result, Text, Value, compare, equal, step, to_text,
};

/// A range that is kept in memory has no more items than this, unless it is an
/// `IntRange`.
const MAX_ITEMS: usize = 10_000_000;

/// `from..to`. The caller keeps the bounds.
pub fn new_range(
    host: &mut dyn Host,
    from: Value,
    to: Value,
    (exclude_from, exclude_to): (bool, bool),
) -> Result<Value> {
    let mut range = Range {
        class: Class::IntRange,
        from,
        to,
        exclude_from,
        exclude_to,
        items: Vec::new(),
    };
    if is_empty(host, from, to, (exclude_from, exclude_to))? {
        range.class = Class::EmptyRange;
        return Ok(host.heap_mut().allocate(Object::Range(range)));
    }
    if let (Value::Integer(a), Value::Integer(b)) = (from, to) {
        if a.abs_diff(b) >= i32::MAX as u32 {
            return host.unsupported("ranges this large");
        }
        return Ok(host.heap_mut().allocate(Object::Range(range)));
    }
    let heap = host.heap();
    let numbers = from.is(heap, Class::Number) && to.is(heap, Class::Number);
    let mut items = RangeItems::new(host, from, to, (exclude_from, exclude_to))?;
    while let Some(item) = items.next(host)? {
        if range.items.len() == MAX_ITEMS {
            return host.unsupported("ranges this large");
        }
        host.keep(item);
        range.items.push(item);
    }
    range.class = Class::NumberRange;
    if !numbers {
        // The bounds of these are the first and last item.
        let ends = range.items.first().zip(range.items.last());
        let Some((first, last)) = ends else {
            return host.unsupported("ranges without items between these values");
        };
        (range.from, range.to) = (*first, *last);
        (range.exclude_from, range.exclude_to) = (false, false);
        range.class = Class::ObjectRange;
    }
    Ok(host.heap_mut().allocate(Object::Range(range)))
}

/// Whether Groovy treats a range as empty without looking at its items.
fn is_empty(
    host: &mut dyn Host,
    from: Value,
    to: Value,
    (exclude_from, exclude_to): (bool, bool),
) -> Result<bool> {
    if !exclude_from && !exclude_to {
        return Ok(false);
    }
    if equal(host, from, to)? {
        return Ok(true);
    }
    if !(exclude_from && exclude_to) {
        return Ok(false);
    }
    let rising = compare(host, from, to)? < 0;
    let next = step(host, from, rising)?;
    let zero = Value::Integer(0);
    let same_sign = (compare(host, from, zero)? >= 0) == (compare(host, to, zero)? >= 0);
    Ok(equal(host, next, to)? && same_sign)
}

/// Goes through the items of a range without keeping them in memory.
#[derive(Debug)]
pub struct RangeItems {
    /// The item before the next one, or the first one if `started` is false.
    current: Value,
    last: Value,
    descending: bool,
    exclude_last: bool,
    started: bool,
    done: bool,
}

impl RangeItems {
    /// Starts with the first item.
    pub fn new(
        host: &mut dyn Host,
        from: Value,
        to: Value,
        (exclude_from, exclude_to): (bool, bool),
    ) -> Result<Self> {
        for (value, name) in [(from, "from"), (to, "to")] {
            if value == Value::Null && !exclude_from && !exclude_to {
                return Err(Fault::illegal_argument(format!(
                    "Must specify a non-null value for the '{name}' index in a Range"
                )));
            }
        }
        check_bounds(host, from, to)?;
        if exclude_from
            && exclude_to
            && from.is_text(host.heap())
            && to_text(host, from)?.len() != 1
        {
            return host.unsupported("ranges between these values");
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
            descending: compare(host, from, to)? > 0,
            exclude_last: exclude_to,
            started: false,
            done: false,
        };
        if exclude_from {
            items.next(host)?;
        }
        Ok(items)
    }

    /// The next item. The caller keeps the returned items and the bounds alive.
    pub fn next(&mut self, host: &mut dyn Host) -> Result<Option<Value>> {
        if self.done {
            return Ok(None);
        }
        if self.started {
            // Integers would wrap around after the largest one.
            if compare(host, self.current, self.last)? == 0 {
                self.done = true;
                return Ok(None);
            }
            self.current = step(host, self.current, !self.descending)?;
        }
        self.started = true;
        let order = compare(host, self.current, self.last)?;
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
fn check_bounds(host: &mut dyn Host, from: Value, to: Value) -> Result<()> {
    let heap = host.heap();
    let is_number = |value: Value| value.is(heap, Class::Number);
    let simple = if from.is_text(heap) && to.is_text(heap) {
        // Only the last character changes.
        let (from, to) = (to_text(host, from)?, to_text(host, to)?);
        let prefix = |text: &Text| text.slice(0, text.len().saturating_sub(1));
        !from.is_empty() && from.len() == to.len() && prefix(&from) == prefix(&to)
    } else if let (Value::Character(_), Value::Character(_)) = (from, to) {
        true
    } else if let (Some(Object::Time(a)), Some(Object::Time(b))) =
        (heap.object(from), heap.object(to))
    {
        // A `ZoneOffset` has an order but no `next()`.
        a.compare(b).is_some() && a.class() != Class::ZoneOffset
    } else {
        is_number(from) && is_number(to)
    };
    if simple {
        Ok(())
    } else {
        host.unsupported("ranges between these values")
    }
}
