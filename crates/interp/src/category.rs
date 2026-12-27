//! Categories: while the closure of `use` runs, the static methods of the
//! given classes act as methods of the values their first parameter takes.

use rustgroovy_runtime::{Class, Fault, Host, Result, Value, capitalized, has_method};
use rustgroovy_sema::hir::Returns;

use crate::Interpreter;
use crate::meta::FIXED;

impl Interpreter<'_> {
    /// `use(Category, ..., closure)` or `use([Category, ...], closure)`.
    pub(crate) fn use_categories(&mut self, start: usize) -> Result<Value> {
        let args = self.args(start);
        let [first, .., closure] = args[..] else {
            let message = "Expecting at least 2 arguments, a category class and a Closure";
            return Err(Fault::illegal_argument(message));
        };
        let classes = match self.state.heap.items(first) {
            Some(items) if args.len() == 2 => items.to_vec(),
            _ => args[..args.len() - 1].to_vec(),
        };
        let mut categories = Vec::new();
        for (number, class) in classes.into_iter().enumerate() {
            let Value::Class(class) = class else {
                let message = format!("Expecting a Category Class for argument {number}");
                return Err(Fault::illegal_argument(message));
            };
            let Some(index) = class.index() else {
                return self.refuse("categories of libraries");
            };
            let methods = &self.code(index).methods;
            if let Some(method) = methods
                .iter()
                .find(|method| method.is_static && FIXED.contains(&method.function.name.as_str()))
            {
                let name = &method.function.name;
                return self.refuse(&format!("a category with the method {name}"));
            }
            categories.push(index);
        }
        if !closure.is(&self.state.heap, Class::Closure) {
            return self.refuse("use() without a closure as its last argument");
        }
        for &index in &categories {
            self.add_category_getters(index);
        }
        let depth = self.categories.len();
        self.categories.extend(categories);
        let result = self.call_closure(closure, self.stack.len(), "doCall");
        self.categories.truncate(depth);
        if depth == 0 {
            self.category_getters.clear();
        }
        result
    }

    /// Calls the method of a category in use that takes the receiver and the
    /// arguments from `start`. Returns `None` if there is none.
    pub(crate) fn call_category(
        &mut self,
        receiver: Value,
        name: &str,
        start: usize,
    ) -> Result<Option<Value>> {
        self.call_category_in_order(receiver, name, start, true)
    }

    fn call_category_in_order(
        &mut self,
        receiver: Value,
        name: &str,
        start: usize,
        last_wins: bool,
    ) -> Result<Option<Value>> {
        if self.categories.is_empty() {
            return Ok(None);
        }
        let Some(class) = receiver.class(&self.state.heap) else {
            for &index in &self.categories {
                if !self.category_methods(index, name, None)?.is_empty() {
                    return self.refuse("calling a method of a category on null");
                }
            }
            return Ok(None);
        };
        // For methods the last category that has them wins, but for getters
        // and setters Groovy takes the first.
        let mut order = self.categories.clone();
        if last_wins {
            order.reverse();
        }
        let mut found = Vec::new();
        for index in order {
            let methods = self.category_methods(index, name, Some(class))?;
            if !methods.is_empty() {
                found.push((index, methods));
            }
        }
        let mut found = found.into_iter();
        let Some((index, methods)) = found.next() else {
            return Ok(None);
        };
        let self_class = |this: &Self, index: usize, method: usize| {
            this.code(index).methods[method].function.params[0].class
        };
        let selves: Vec<Class> = methods
            .iter()
            .map(|&m| self_class(self, index, m))
            .collect();
        if found.any(|(other, others)| {
            others
                .iter()
                .any(|&m| !selves.contains(&self_class(self, other, m)))
        }) {
            return self.refuse("methods of several categories in use for the same value");
        }

        let top = self.stack.len();
        self.stack.push(receiver);
        self.stack.extend_from_within(start..top);
        let casts = self.casts.len();
        self.copy_casts(start, top + 1);
        let program = self.program;
        let functions = methods
            .iter()
            .map(|&m| &program.classes[index].methods[m].function);
        let result = match self.choose_variant(functions, top, &[]) {
            Ok(Some((number, used))) => {
                let method = methods[number];
                let own_self = self_class(self, index, method);
                if self.has_closer_method(receiver, class, own_self, name, start, top) {
                    self.refuse(
                        "a method of a category that the value has for a more special class",
                    )
                } else {
                    let category = Value::Class(self.code(index).class);
                    self.run_method(category, index, method, used, top)
                        .map(Some)
                }
            }
            other => other.map(|_| None),
        };
        self.casts.truncate(casts);
        self.stack.truncate(top);
        result
    }

    /// Reads a property through a getter of a category in use.
    pub(crate) fn read_category(&mut self, receiver: Value, name: &str) -> Result<Option<Value>> {
        if self.categories.is_empty() || receiver == Value::Null {
            return Ok(None);
        }
        let Some(getter) = self.category_getters.get(&capitalized(name)).cloned() else {
            return Ok(None);
        };
        if self.reads_from_text(receiver, name, &getter)? {
            return Err(Fault::illegal_argument("argument type mismatch"));
        }
        self.call_category_in_order(receiver, &getter, self.stack.len(), false)
    }

    /// Reads a property of a GString through a getter of a category that takes
    /// a `String`. Groovy only converts the GString for `object.name`, and
    /// fails wherever else a property is read.
    pub(crate) fn read_text_category(
        &mut self,
        receiver: Value,
        name: &str,
    ) -> Result<Option<Value>> {
        if self.categories.is_empty() {
            return Ok(None);
        }
        let Some(getter) = self.category_getters.get(&capitalized(name)).cloned() else {
            return Ok(None);
        };
        if !self.reads_from_text(receiver, name, &getter)? {
            return Ok(None);
        }
        let text = self.text_of(receiver, false)?;
        self.kept.push(text);
        self.call_category_in_order(text, &getter, self.stack.len(), false)
    }

    /// Whether only the text of a GString has a property that this getter of a
    /// category reads.
    fn reads_from_text(&self, receiver: Value, name: &str, getter: &str) -> Result<bool> {
        let class = Class::GStringImpl;
        // The accessors that Groovy's class for GStrings declares go first.
        let is_own = matches!(
            name,
            "blank" | "bytes" | "class" | "strings" | "valueCount" | "values"
        );
        if is_own || receiver.class(&self.state.heap) != Some(class) {
            return Ok(false);
        }
        Ok(!self.has_category_method(getter, class)?
            && self.has_category_method(getter, Class::String)?)
    }

    /// Whether a category in use has a method with this name for a class.
    pub(crate) fn has_category_method(&self, name: &str, class: Class) -> Result<bool> {
        for &index in &self.categories {
            if !self.category_methods(index, name, Some(class))?.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Notes which methods of a category read properties. `isName` only does if
    /// it returns a `boolean`, and goes before `getName`.
    fn add_category_getters(&mut self, index: usize) {
        for prefix in ["get", "is"] {
            for method in &self.code(index).methods {
                let function = &method.function;
                if method.is_static
                    && function.overloads.iter().any(|used| used.len() == 1)
                    && (prefix == "get"
                        || function.returns == Returns::Value(Class::PrimitiveBoolean))
                    && let Some(property) = function.name.strip_prefix(prefix)
                    && !property.is_empty()
                {
                    let property = capitalized(property);
                    self.category_getters
                        .insert(property, function.name.clone());
                }
            }
        }
    }

    /// Sets a property through a setter of a category in use. Returns `false`
    /// if there is none.
    pub(crate) fn write_category(
        &mut self,
        receiver: Value,
        name: &str,
        value: Value,
    ) -> Result<bool> {
        if self.categories.is_empty() {
            return Ok(false);
        }
        let setter = format!("set{}", capitalized(name));
        let top = self.stack.len();
        self.stack.push(value);
        let set = self.call_category_in_order(receiver, &setter, top, false);
        self.stack.truncate(top);
        let is_set = set?.is_some();
        let class = receiver.class(&self.state.heap);
        for &index in self.categories.iter().filter(|_| !is_set) {
            if !self.category_methods(index, &setter, class)?.is_empty() {
                return self.refuse("converting a value for a setter of a category");
            }
        }
        Ok(is_set)
    }

    /// The static methods of a category with this name whose first
    /// parameter takes a value of `class`, or any value if `None`.
    fn category_methods(
        &self,
        index: usize,
        name: &str,
        class: Option<Class>,
    ) -> Result<Vec<usize>> {
        let mut found = Vec::new();
        for (number, method) in self.code(index).methods.iter().enumerate() {
            let function = &method.function;
            if method.is_static
                && function.name == name
                && let Some(param) = function.params.first()
                && class.map_or(Ok(true), |class| self.is_subclass(class, param.class))?
            {
                found.push(number);
            }
        }
        Ok(found)
    }

    /// Whether the receiver has a method with this name of its own that is
    /// declared for a more special class than `own_self`, where Groovy calls
    /// its own method. Any other method of its own loses to the category.
    fn has_closer_method(
        &self,
        receiver: Value,
        class: Class,
        own_self: Class,
        name: &str,
        start: usize,
        top: usize,
    ) -> bool {
        if let Some((index, is_class)) = self.own_class(receiver) {
            let methods = self.methods(index, name, is_class);
            return methods
                .own
                .first()
                .is_some_and(|&(declaring, _)| !own_self.extends(self.code(declaring).class));
        }
        let args = &self.stack[start..top];
        own_self != class && has_method(&self.state.heap, receiver, name, args)
    }
}
