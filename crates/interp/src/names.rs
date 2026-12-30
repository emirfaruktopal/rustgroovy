//! Properties and variables, with the rules by which closures find them.

use rustgroovy_runtime::{
    Class, Closure, ClosureKind, Fault, Object, Result, Value, capitalized, class_name,
    has_library_method, has_property, missing_property, missing_variable, other_spelling,
    read_only_property, script_has_property, write_only_property,
};
use rustgroovy_sema::hir::Variable;
use rustgroovy_stdlib::{closure_property, get_property, set_closure_property, set_property};

use crate::Interpreter;

impl Interpreter<'_> {
    /// Sets a new local variable. Closures share it through an object.
    pub(crate) fn declare(&mut self, slot: usize, shared: bool, value: Value) {
        let value = if shared {
            self.state.heap.allocate(Object::Variable(value))
        } else {
            value
        };
        self.stack[self.base + slot] = value;
    }

    pub(crate) fn load(&self, slot: usize, shared: bool) -> Value {
        let value = self.stack[self.base + slot];
        match self.state.heap.object(value) {
            Some(Object::Variable(value)) if shared => *value,
            _ => value,
        }
    }

    pub(crate) fn store(&mut self, slot: usize, shared: bool, value: Value) {
        let place = &mut self.stack[self.base + slot];
        if !shared {
            *place = value;
        } else if let Some(Object::Variable(old)) = self.state.heap.object_mut(*place) {
            *old = value;
        }
    }

    pub(crate) fn read(&mut self, variable: Variable) -> Result<Value> {
        match variable {
            Variable::Local(slot, _) => Ok(self.stack[self.base + slot]),
            Variable::Shared(slot, _) => {
                match self.state.heap.object(self.stack[self.base + slot]) {
                    Some(Object::Variable(value)) => Ok(*value),
                    _ => unreachable!("shared variables are objects"),
                }
            }
            Variable::Global(index) => {
                if self.has_plain_scope(self.closure) {
                    if let Some(value) = self.state.globals[index] {
                        return Ok(value);
                    }
                    let program = self.program;
                    return self.read_script_property(&program.globals[index]);
                }
                let program = self.program;
                self.read_in_closure(self.closure, &program.globals[index])
            }
            Variable::Field(slot, _) => Ok(self.field(self.this, slot)),
            Variable::Static(class, slot, _) => self.static_value(class, slot),
        }
    }

    pub(crate) fn write(&mut self, variable: Variable, value: Value) -> Result<()> {
        match variable {
            Variable::Local(slot, Class::Object) => self.stack[self.base + slot] = value,
            Variable::Local(slot, class) | Variable::Shared(slot, class) => {
                let shared = matches!(variable, Variable::Shared(..));
                let value = rustgroovy_runtime::cast(self, value, class)?;
                self.store(slot, shared, value);
            }
            Variable::Global(index) => {
                if self.has_plain_scope(self.closure) {
                    self.write_global(index, value)?;
                } else {
                    let program = self.program;
                    let name = &program.globals[index];
                    self.write_in_closure(self.closure, name, value)?;
                }
            }
            Variable::Field(slot, class) => {
                let value = rustgroovy_runtime::cast(self, value, class)?;
                self.set_field(self.this, slot, value);
            }
            Variable::Static(index, slot, class) => {
                let value = rustgroovy_runtime::cast(self, value, class)?;
                self.set_static(index, slot, value)?;
            }
        }
        Ok(())
    }

    fn write_global(&mut self, index: usize, value: Value) -> Result<()> {
        let mut fields = self.program.fields.iter();
        let value = match fields.find(|field| field.global == index) {
            Some(field) if field.is_final => {
                return self.refuse("changing a final field of the script");
            }
            Some(field) => self.field_value(field.class, value)?,
            None => value,
        };
        self.state.globals[index] = Some(value);
        Ok(())
    }

    /// Converts the value for a field of the script.
    pub(crate) fn field_value(&mut self, class: Class, value: Value) -> Result<Value> {
        // Groovy throws a `WrongMethodTypeException` for some of them.
        if class == Class::Boolean.boxed() && value.is(&self.state.heap, Class::Number) {
            return self.refuse("a number as the value of a boolean field of the script");
        }
        rustgroovy_runtime::cast(self, value, class)
    }

    /// Whether the code of a closure, or of a method for null, finds nothing
    /// but the members of the script.
    pub(crate) fn has_plain_scope(&self, mut closure: Value) -> bool {
        while let Some(code) = closure.as_closure(&self.state.heap) {
            // `Closure.TO_SELF` does not look at the owner.
            if code.delegate != code.owner || code.strategy > 3 {
                return false;
            }
            closure = code.owner;
        }
        matches!(closure, Value::Null | Value::Script)
    }

    /// Where a closure looks for names, in order.
    pub(crate) fn targets(&self, closure: Value) -> [Value; 2] {
        let Some(Closure {
            owner,
            delegate,
            strategy,
            ..
        }) = closure.as_closure(&self.state.heap)
        else {
            return [Value::Null; 2];
        };
        let (owner, delegate) = (*owner, *delegate);
        let targets = match strategy {
            1 => [delegate, owner],
            2 => [owner, Value::Null],
            3 => [delegate, Value::Null],
            4 => return [Value::Null; 2],
            _ => [owner, delegate],
        };
        match targets {
            [first, second] if first == second => [first, Value::Null],
            targets => targets,
        }
    }

    /// Reads `receiver.name` as the code that runs does it, with the private
    /// getter of its class before that of a subclass. Groovy forgets this in
    /// `use`, and for objects whose own metaclass changed.
    pub(crate) fn read_direct(&mut self, receiver: Value, name: &str) -> Result<Value> {
        let index = receiver
            .as_instance(&self.state.heap)
            .and_then(|object| object.class.index());
        if let Some(index) = index
            && let Some((class, method)) = self.private_getter(index, name)
            && self.categories.is_empty()
            && !self.has_own_additions(receiver)
            && !self.has_added_getter(receiver, name)?
        {
            let top = self.stack.len();
            return self.run_method(receiver, class, method, &[], top);
        }
        self.read_property(receiver, name)
    }

    pub(crate) fn read_property(&mut self, receiver: Value, name: &str) -> Result<Value> {
        if receiver == Value::Script {
            return self.read_script_property(name);
        }
        if let Some(parts) = receiver.as_proxy(&self.state.heap) {
            return self.read_proxy(receiver, parts, name);
        }
        if let Some(Closure { kind, .. }) = receiver.as_closure(&self.state.heap) {
            let is_method = matches!(kind, ClosureKind::Method(..));
            if let Some(value) = closure_property(self, receiver, name)? {
                return Ok(value);
            }
            if is_method {
                return self.refuse("looking for names in a method closure");
            }
            return self.read_in_closure(receiver, name);
        }
        if let Some(Object::MetaClass { .. }) = self.state.heap.object(receiver) {
            return self.read_meta_class(receiver, name);
        }
        if name == "metaClass" {
            return self.meta_class(receiver);
        }
        if let Value::Class(class) = receiver
            && let Some(value) = self.read_added_static(class, name)?
        {
            return Ok(value);
        }
        if let Some(value) = self.read_category(receiver, name)? {
            return Ok(value);
        }
        if let Some(value) = self.read_member(receiver, name)? {
            return Ok(value);
        }
        if let Some(class) = self.java_class(receiver) {
            return self.read_java(receiver, class, name);
        }
        let has_own = |this: &Self, name: &str| has_library_property(this, receiver, name);
        if let Some(value) = self.read_added(receiver, name, &has_own)? {
            return Ok(value);
        }
        get_property(self, receiver, name)
    }

    fn read_script_property(&mut self, name: &str) -> Result<Value> {
        let index = self.state.names.iter().position(|global| global == name);
        if let Some(value) = index.and_then(|index| self.state.globals[index]) {
            return Ok(value);
        }
        if let Some(other) = other_spelling(name) {
            let mut fields = self.program.fields.iter();
            if let Some(field) = fields.find(|field| self.state.names[field.global] == other) {
                return Ok(self.state.globals[field.global].unwrap_or(Value::Null));
            }
        }
        self.check_script_property(name)?;
        match self.call_script_hook("propertyMissing", name, None)? {
            Some(value) => Ok(value),
            None => {
                let fields = self.program.fields.iter();
                let own: Vec<_> = fields
                    .map(|field| self.state.names[field.global].as_str())
                    .collect();
                Err(missing_variable(&self.options.class, &own, name))
            }
        }
    }

    /// Refuses properties that are not variables.
    fn check_script_property(&self, name: &str) -> Result<()> {
        let is_accessor = |method: &str| {
            let prefixes = ["get", "set", "is"].into_iter();
            let mut properties = prefixes.filter_map(|prefix| method.strip_prefix(prefix));
            properties.any(|property| property.eq_ignore_ascii_case(name))
        };
        let mut functions = self.program.functions.iter();
        if script_has_property(name) || functions.any(|function| is_accessor(&function.name)) {
            return Err(Fault::unsupported(format!("`{name}`")));
        }
        Ok(())
    }

    /// Reads a name that a closure finds through its owner or delegate.
    pub(crate) fn read_in_closure(&mut self, closure: Value, name: &str) -> Result<Value> {
        let [first, second] = self.targets(closure);
        let (first, second) = match (first, second) {
            (Value::Null, second) if self.strategy(closure) == 1 => (second, Value::Null),
            targets => targets,
        };
        if self.strategy(closure) == 4 {
            let class = class_name(self, closure);
            let mut fault = missing_property(Class::Closure, name);
            if let Fault::Exception {
                message: Some(message),
                ..
            } = &mut *fault
            {
                *message = message.replace(Class::Closure.name(), &class);
            }
            return Err(fault);
        }
        match self.read_property(first, name) {
            Err(fault) if is_missing_property(&fault) && second != Value::Null => {
                self.read_property(second, name).map_err(|other| {
                    if is_missing_property(&other) {
                        fault
                    } else {
                        other
                    }
                })
            }
            result => result,
        }
    }

    pub(crate) fn strategy(&self, closure: Value) -> i32 {
        let closure = closure.as_closure(&self.state.heap);
        closure.map_or(0, |closure| closure.strategy)
    }

    /// Writes `receiver.name` as the code that runs does it, with a declared
    /// setter before one that `metaClass` added to a subclass.
    pub(crate) fn write_direct(&mut self, receiver: Value, name: &str, value: Value) -> Result<()> {
        if !self.state.meta.is_empty()
            && let Some(object) = receiver.as_instance(&self.state.heap)
            && let Some(index) = object.class.index()
        {
            let setter = format!("set{}", capitalized(name));
            if self.passes_over_added(receiver, index, &setter)?
                && !self.methods(index, &setter, false).own.is_empty()
                && !self.declares(self.code(index).class, "setProperty")
            {
                if !self.write_category(receiver, name, value)? {
                    self.write_declared(receiver, index, false, name, value)?;
                }
                return Ok(());
            }
        }
        self.write_property(receiver, name, value)
    }

    pub(crate) fn write_property(
        &mut self,
        receiver: Value,
        name: &str,
        value: Value,
    ) -> Result<()> {
        if receiver == Value::Script {
            let index = self.state.names.iter().position(|global| global == name);
            let index = match index {
                Some(index) => index,
                None => {
                    self.check_script_property(name)?;
                    self.state.names.push(name.to_owned());
                    self.state.globals.push(None);
                    self.state.names.len() - 1
                }
            };
            return self.write_global(index, value);
        }
        if receiver.as_proxy(&self.state.heap).is_some() {
            return self.refuse("setting a property of an object made from a closure");
        }
        if receiver.as_closure(&self.state.heap).is_some() {
            if set_closure_property(self, receiver, name, value)? {
                return Ok(());
            }
            return self.write_in_closure(receiver, name, value);
        }
        if let Some(Object::MetaClass { .. }) = self.state.heap.object(receiver) {
            return self.add_to_meta_class(receiver, name, value);
        }
        if name == "metaClass" {
            return self.refuse("replacing a metaclass");
        }
        if let Value::Class(class) = receiver
            && self.write_added_static(class, name, value)?
        {
            return Ok(());
        }
        if self.write_category(receiver, name, value)? {
            return Ok(());
        }
        if self.write_member(receiver, name, value)? {
            return Ok(());
        }
        if let Some(class) = self.java_class(receiver) {
            return self.write_java(receiver, class, name, value);
        }
        let has_own = |this: &Self| has_library_property(this, receiver, name);
        if self.write_added(receiver, name, value, &has_own)? {
            return Ok(());
        }
        if self.has_added_getter(receiver, name)?
            && let Some(class) = receiver.class(&self.state.heap)
            && !has_library_method(class, &format!("set{}", capitalized(name)))
        {
            let class = match receiver {
                Value::Class(class) => class,
                _ => class,
            };
            return Err(read_only_property(class, name));
        }
        if self.has_added_setter(receiver, name)?
            && let Some(class) = receiver.class(&self.state.heap)
        {
            return Err(write_only_property(class, name));
        }
        set_property(self, receiver, name, value)
    }

    fn write_in_closure(&mut self, closure: Value, name: &str, value: Value) -> Result<()> {
        if self.strategy(closure) == 4 {
            return self.refuse("setting a variable that a closure does not find");
        }
        let [first, second] = self.targets(closure);
        match self.write_property(first, name, value) {
            Err(fault) if is_not_writable(&fault) && second != Value::Null => {
                self.write_property(second, name, value).map_err(|other| {
                    if is_not_writable(&other) {
                        fault
                    } else {
                        other
                    }
                })
            }
            result => result,
        }
    }
}

/// Whether a value of a library has a property without `metaClass`.
fn has_library_property(this: &Interpreter<'_>, receiver: Value, name: &str) -> bool {
    let class = receiver.class(&this.state.heap);
    class.is_some_and(|class| has_property(class, name))
}

/// Whether a property could not be set, so that Groovy tries the next object.
pub(crate) fn is_not_writable(fault: &Fault) -> bool {
    let is_read_only = matches!(
        fault,
        Fault::Exception {
            class: "groovy.lang.ReadOnlyPropertyException",
            ..
        }
    );
    is_read_only || is_missing_property(fault)
}

pub(crate) fn is_missing_property(fault: &Fault) -> bool {
    matches!(
        fault,
        Fault::Exception {
            class: "groovy.lang.MissingPropertyException",
            ..
        }
    )
}
