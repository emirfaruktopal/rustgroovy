use std::rc::Rc;

use num_bigint::BigInt;

use crate::{BigDecimal, GString, Object, Text, Value};

/// Refers to an object on the [`Heap`]. It becomes invalid when the object is
/// collected, and using it after that is detected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Handle {
    index: u32,
    generation: u32,
}

#[derive(Debug)]
struct Slot {
    generation: u32,
    marked: bool,
    object: Option<Object>,
}

/// All objects of a running script.
///
/// The heap never collects on its own. Whoever runs the script calls
/// [`collect`](Self::collect) with everything that is still in use.
#[derive(Debug)]
pub struct Heap {
    slots: Vec<Slot>,
    free: Vec<u32>,
    /// Estimated bytes allocated since the last collection.
    allocated: usize,
    /// When to collect next.
    threshold: usize,
    always_collect: bool,
}

const MIN_THRESHOLD: usize = 8 << 20;

impl Default for Heap {
    fn default() -> Self {
        Self::new()
    }
}

impl Heap {
    /// Creates an empty heap.
    pub fn new() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            allocated: 0,
            threshold: MIN_THRESHOLD,
            always_collect: false,
        }
    }

    /// Makes [`should_collect`](Self::should_collect) always say yes. This
    /// finds values that the caller of `collect` forgot.
    pub fn always_collect(&mut self) {
        self.always_collect = true;
    }

    /// Whether enough was allocated for a collection to be worth it.
    pub fn should_collect(&self) -> bool {
        self.allocated >= self.threshold || self.always_collect
    }

    /// Puts an object on the heap.
    pub fn allocate(&mut self, object: Object) -> Value {
        self.allocated += size_of::<Slot>() + object.size();
        let index = match self.free.pop() {
            Some(index) => {
                self.slots[index as usize].object = Some(object);
                index
            }
            None => {
                self.slots.push(Slot {
                    generation: 0,
                    marked: false,
                    object: Some(object),
                });
                u32::try_from(self.slots.len() - 1).expect("fewer than 2^32 objects fit in memory")
            }
        };
        Value::Object(Handle {
            index,
            generation: self.slots[index as usize].generation,
        })
    }

    /// Allocates a `String`.
    pub fn string(&mut self, text: impl Into<Text>) -> Value {
        self.allocate(Object::String(text.into()))
    }

    /// Allocates a `GString`.
    pub fn gstring(&mut self, texts: Rc<[Text]>, values: Vec<Value>) -> Value {
        self.allocate(Object::GString(GString { texts, values }))
    }

    /// Allocates a `BigInteger`.
    pub fn big_integer(&mut self, value: BigInt) -> Value {
        self.allocate(Object::BigInteger(value))
    }

    /// Allocates a `BigDecimal`.
    pub fn big_decimal(&mut self, value: BigDecimal) -> Value {
        self.allocate(Object::BigDecimal(value))
    }

    /// The object behind a handle.
    ///
    /// # Panics
    ///
    /// If the object was collected, which is a bug in the caller of
    /// [`collect`](Self::collect).
    pub fn get(&self, handle: Handle) -> &Object {
        let slot = &self.slots[handle.index as usize];
        match &slot.object {
            Some(object) if slot.generation == handle.generation => object,
            _ => panic!("an object was collected while it was still in use"),
        }
    }

    /// The number of objects.
    pub fn len(&self) -> usize {
        self.slots.len() - self.free.len()
    }

    /// Whether there are no objects.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Frees every object that `roots` does not lead to.
    pub fn collect(&mut self, roots: impl IntoIterator<Item = Value>) {
        let mut pending: Vec<Value> = Vec::new();
        for root in roots {
            pending.push(root);
            while let Some(value) = pending.pop() {
                let Value::Object(handle) = value else {
                    continue;
                };
                // Checks that the handle is still valid.
                self.get(handle);
                let slot = &mut self.slots[handle.index as usize];
                if !std::mem::replace(&mut slot.marked, true) {
                    pending.extend(slot.object.iter().flat_map(Object::references));
                }
            }
        }

        let mut live = 0;
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if std::mem::take(&mut slot.marked) {
                live += size_of::<Slot>() + slot.object.as_ref().map_or(0, Object::size);
            } else if slot.object.take().is_some() && slot.generation < u32::MAX {
                // A slot whose generations are used up is not used again.
                slot.generation += 1;
                self.free.push(index as u32);
            }
        }
        self.allocated = 0;
        self.threshold = live.max(MIN_THRESHOLD);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_what_the_roots_lead_to() {
        let mut heap = Heap::new();
        let kept = heap.string("kept");
        heap.string("dropped");
        let texts: Rc<[Text]> = [Text::from("<"), Text::from(">")].into();
        let outer = heap.gstring(texts, vec![kept]);
        assert_eq!(heap.len(), 3);

        heap.collect([outer, Value::Integer(1)]);
        assert_eq!(heap.len(), 2);
        assert_eq!(outer.to_text(&heap), Text::from("<kept>"));

        heap.collect([]);
        assert!(heap.is_empty());
    }

    #[test]
    fn reuses_slots() {
        let mut heap = Heap::new();
        heap.string("a");
        heap.collect([]);
        let b = heap.string("b");
        assert_eq!(heap.slots.len(), 1);
        assert_eq!(b.to_text(&heap), Text::from("b"));
    }

    #[test]
    #[should_panic(expected = "collected while it was still in use")]
    fn detects_stale_handles() {
        let mut heap = Heap::new();
        let a = heap.string("a");
        heap.collect([]);
        heap.string("b");
        a.to_text(&heap);
    }

    #[test]
    fn marks_deep_structures_without_recursion() {
        let mut heap = Heap::new();
        let texts: Rc<[Text]> = [Text::from(""), Text::from("")].into();
        let mut value = heap.string("x");
        for _ in 0..200_000 {
            value = heap.gstring(texts.clone(), vec![value]);
        }
        heap.collect([value]);
        assert_eq!(heap.len(), 200_001);
    }

    #[test]
    fn asks_for_a_collection_after_many_allocations() {
        let mut heap = Heap::new();
        assert!(!heap.should_collect());
        heap.string("x".repeat(MIN_THRESHOLD));
        assert!(heap.should_collect());
        heap.collect([]);
        assert!(!heap.should_collect());
    }
}
