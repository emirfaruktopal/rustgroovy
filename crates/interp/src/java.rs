//! Calls of Java classes, whose code runs in a JVM.

use std::rc::Rc;

use rustgroovy_jvm::{Jvm, Method, Returned};
use rustgroovy_runtime::{
    Argument, Choice, Class, Fault, Instance, Object, Value, adds_method, cast_argument, choose,
    collects, has_method,
};
use rustgroovy_stdlib::call_method;

use crate::{Interpreter, Result};

impl Interpreter<'_> {
    /// The Java class that a value is, or that it is an object of.
    pub(crate) fn java_class(&self, value: Value) -> Option<Class> {
        let class = match value {
            Value::Class(class) => class,
            _ => value.as_instance(&self.state.heap)?.class,
        };
        class.is_java().then_some(class)
    }

    pub(crate) fn refuse_java_property<T>(&self, class: Class, name: &str) -> Result<T> {
        self.refuse(&format!("the property {}.{name} of Java", class.name()))
    }

    /// Groovy adds methods to some Java classes, so it may have this one.
    pub(crate) fn missing_java(&self, receiver: Value, name: &str) -> Box<Fault> {
        let class = self.java_class(receiver).map_or("", Class::name);
        Fault::unsupported(format!("the method {class}.{name}() with these arguments"))
    }

    /// Calls a method of a Java class or object, or one that Groovy adds to
    /// every object. Returns `None` if there is neither.
    pub(crate) fn call_java(
        &mut self,
        receiver: Value,
        name: &str,
        start: usize,
    ) -> Result<Option<Value>> {
        let Some(class) = self.java_class(receiver) else {
            return Ok(None);
        };
        let is_static = matches!(receiver, Value::Class(_));
        let java = self.jvm();
        let methods = java.methods(class, name)?;
        let methods: Vec<_> = methods
            .iter()
            .filter(|method| method.is_static || !is_static)
            .collect();
        let args = self.args(start);
        let Some(method) = self.choose_java(&methods, start)? else {
            // Every class has the methods of `Class` as well.
            if is_static || has_method(&self.state.heap, receiver, name, &args) {
                return call_method(self, receiver, name, &args).map(Some);
            }
            return Ok(None);
        };
        let fits = |(param, arg): (&Class, &Value)| arg.class(&self.state.heap) == Some(*param);
        let is_exact = method.params.iter().zip(&args).all(fits);
        // Groovy takes an object for these, like the methods of the same name in
        // Java. Its other methods could be closer to the arguments.
        let is_same = matches!(name, "isCase" | "print" | "println");
        if !is_static
            && !is_exact
            && !is_same
            && adds_method(&self.state.heap, receiver, name, &args)
        {
            let class = class.name();
            return self.refuse(&format!("{class}.{name}(), which Groovy has as well"));
        }
        let receiver = if method.is_static {
            Value::Null
        } else {
            receiver
        };
        self.run_java(&java, method, receiver, start).map(Some)
    }

    /// `new Class(args)`. The arguments are on the stack from `start` on.
    pub(crate) fn construct_java(&mut self, class: Class, start: usize) -> Result<Value> {
        let java = self.jvm();
        let constructors = java.methods(class, "")?;
        let constructors: Vec<_> = constructors.iter().collect();
        match self.choose_java(&constructors, start)? {
            Some(constructor) => self.run_java(&java, constructor, Value::Null, start),
            None => {
                let class = class.name();
                self.refuse(&format!("creating objects of {class} from these arguments"))
            }
        }
    }

    fn jvm(&self) -> Rc<Jvm> {
        let java = self.state.java.as_ref();
        Rc::clone(java.expect("only a JVM finds Java classes"))
    }

    fn java_arguments(&self, start: usize) -> Vec<Argument> {
        let args = self.stack[start..].iter();
        args.map(|arg| self.argument(*arg)).collect()
    }

    fn choose_java<'m>(&self, methods: &[&'m Method], start: usize) -> Result<Option<&'m Method>> {
        let params: Vec<&[Class]> = methods.iter().map(|method| &method.params[..]).collect();
        match choose(&params, &self.java_arguments(start)) {
            Choice::None => Ok(None),
            Choice::Ambiguous => self.refuse("calls that several methods accept equally well"),
            Choice::Method(index) if methods[index].is_hidden => {
                self.refuse("calls of Java methods that are not public")
            }
            Choice::Method(index) => Ok(Some(methods[index])),
        }
    }

    fn run_java(
        &mut self,
        java: &Jvm,
        method: &Method,
        receiver: Value,
        start: usize,
    ) -> Result<Value> {
        let params = &method.params;
        let fixed = params.len().saturating_sub(1);
        let rest = collects(params, &self.java_arguments(start)).then_some(fixed);
        // A single parameter receives null if the argument is missing.
        while rest.is_none() && self.stack.len() - start < params.len() {
            self.stack.push(Value::Null);
        }
        for index in 0..self.stack.len() - start {
            let param = match rest {
                Some(fixed) if index >= fixed => params[fixed].element(),
                _ => Some(params[index]),
            };
            let value = self.stack[start + index];
            self.stack[start + index] = cast_argument(self, value, param.unwrap_or(Class::Object))?;
        }
        let args = self.args(start);
        let heap = &mut self.state.heap;
        let returned = java.call(heap, method, receiver, &args, rest, &mut *self.out)?;
        match returned {
            Returned::Value(value) => Ok(value),
            Returned::Object(number, class) => self.java_object(number, class),
        }
    }

    /// The value for an object in the JVM, which is always the same.
    fn java_object(&mut self, number: usize, class: Class) -> Result<Value> {
        if number == self.state.java_objects.len() {
            let object = Instance {
                class,
                fields: vec![Value::Integer(number as i32)],
                captured: Default::default(),
            };
            let object = Object::Instance(Box::new(object));
            let object = self.state.heap.allocate(object);
            self.state.java_objects.push(object);
        }
        if !is_opaque(class) {
            let class = class.name();
            return self.refuse(&format!("objects of {class} from Java"));
        }
        Ok(self.state.java_objects[number])
    }
}

/// Whether Groovy does nothing with objects of a class but call their methods.
fn is_opaque(class: Class) -> bool {
    const SPECIAL: [Class; 5] = [
        Class::Iterable,
        Class::Map,
        Class::Entry,
        Class::CharSequence,
        Class::Number,
    ];
    class.is_java()
        && !class.is_throwable()
        && !class.extends(Class::iterator())
        && !SPECIAL.iter().any(|special| class.extends(*special))
}
