use crate::{Class, Fault, Heap, Object, Result, Table, Text, Value};

/// What the operations on values need from whoever runs the script, because
/// some of them call closures.
///
/// Calling a closure can collect garbage. Values that are needed afterwards
/// must be in use by the script or marked with [`keep`](Self::keep). Whoever
/// calls an operation keeps the values it passes.
pub trait Host {
    /// The objects of the script.
    fn heap(&self) -> &Heap;

    /// The objects of the script, to change them.
    fn heap_mut(&mut self) -> &mut Heap;

    /// Calls a closure. The arguments are kept during the call.
    fn call(&mut self, closure: Value, args: &[Value]) -> Result<Value>;

    /// Calls a method of any value, also one that the script defines.
    fn invoke(&mut self, receiver: Value, name: &str, args: &[Value]) -> Result<Value>;

    /// Creates an object of a class that the script or a library defines.
    fn construct(&mut self, class: Class, args: &[Value]) -> Result<Value>;

    /// Copies a collection that stays in a JVM: a map to a `LinkedHashMap`, a set
    /// to a `LinkedHashSet` and any other to an `ArrayList`. The copy is kept.
    fn copy_java(&mut self, collection: Value) -> Result<Value>;

    /// Reads a property of any value.
    fn property(&mut self, receiver: Value, name: &str) -> Result<Value>;

    /// The properties of an object of a script class, in the order in which
    /// Groovy lists them. Calls the getters and keeps the values.
    fn properties(&mut self, object: Value) -> Result<Vec<(String, Value)>>;

    /// Keeps a value until the current method call of the script ends, or until
    /// [`release`](Self::release).
    fn keep(&mut self, value: Value);

    /// Whether a class is `above` or below it, also if only Java knows that.
    fn is_subclass(&self, class: Class, above: Class) -> Result<bool>;

    /// How many values are kept.
    fn kept(&self) -> usize;

    /// Forgets all but the first `count` values that are kept.
    fn release(&mut self, count: usize);

    /// Fails if so many calls are nested that the stack could overflow.
    fn check_stack(&self) -> Result<()>;

    /// Prints text.
    fn print(&mut self, text: &str);

    /// The name of the script's class.
    fn script_class(&self) -> &str;

    /// The name of the class of a closure in the script.
    fn closure_class(&self, index: usize) -> String;

    /// The classes of the parameters of closure number `index`.
    fn closure_params(&self, index: usize) -> Vec<Class>;
}

impl dyn Host + '_ {
    /// Allocates a `String`.
    pub fn string(&mut self, text: impl Into<Text>) -> Value {
        self.heap_mut().string(text)
    }

    /// Allocates an `ArrayList`.
    pub fn list(&mut self, items: Vec<Value>) -> Value {
        self.heap_mut().list(items)
    }

    /// Allocates an `ArrayList` and keeps it.
    pub fn new_list(&mut self) -> Value {
        let list = self.list(Vec::new());
        self.keep(list);
        list
    }

    /// The object of a value that has one.
    pub fn object(&self, value: Value) -> Option<&Object> {
        self.heap().object(value)
    }

    /// The table of a map or set.
    ///
    /// # Panics
    ///
    /// If the value is neither.
    pub fn table(&self, value: Value) -> &Table {
        self.heap().table(value).expect("a map or set")
    }

    /// The table of a map or set, to change it.
    ///
    /// # Panics
    ///
    /// If the value is neither.
    pub fn table_mut(&mut self, value: Value) -> &mut Table {
        self.heap_mut().table_mut(value).expect("a map or set")
    }

    /// The fault for a feature that is missing.
    pub fn unsupported<T>(&self, feature: &str) -> Result<T> {
        Err(Fault::unsupported(feature))
    }
}

/// A host for tests that cannot call closures.
#[cfg(test)]
#[derive(Debug, Default)]
pub(crate) struct Plain(pub(crate) Heap);

#[cfg(test)]
impl Host for Plain {
    fn heap(&self) -> &Heap {
        &self.0
    }
    fn heap_mut(&mut self) -> &mut Heap {
        &mut self.0
    }
    fn call(&mut self, _: Value, _: &[Value]) -> Result<Value> {
        unimplemented!("closures")
    }
    fn invoke(&mut self, _: Value, _: &str, _: &[Value]) -> Result<Value> {
        unimplemented!("methods")
    }
    fn construct(&mut self, _: Class, _: &[Value]) -> Result<Value> {
        unimplemented!("classes")
    }
    fn copy_java(&mut self, _: Value) -> Result<Value> {
        unimplemented!("Java")
    }
    fn property(&mut self, _: Value, _: &str) -> Result<Value> {
        unimplemented!("properties")
    }
    fn properties(&mut self, _: Value) -> Result<Vec<(String, Value)>> {
        unimplemented!("properties")
    }
    fn is_subclass(&self, class: Class, above: Class) -> Result<bool> {
        Ok(class.extends(above))
    }
    fn keep(&mut self, _: Value) {}
    fn kept(&self) -> usize {
        0
    }
    fn release(&mut self, _: usize) {}
    fn check_stack(&self) -> Result<()> {
        Ok(())
    }
    fn print(&mut self, _: &str) {}
    fn script_class(&self) -> &str {
        "Script1"
    }
    fn closure_class(&self, index: usize) -> String {
        format!("Script1$_run_closure{}", index + 1)
    }
    fn closure_params(&self, _: usize) -> Vec<Class> {
        Vec::new()
    }
}
