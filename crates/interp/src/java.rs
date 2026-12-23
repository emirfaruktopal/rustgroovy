//! Calls of Java classes, whose code runs in a JVM.

use std::rc::Rc;

use rustgroovy_jvm::{Callback, Jvm, Method, Reply, Returned};
use rustgroovy_runtime::{
    Argument, Choice, Class, Fault, Host, Object, Value, added_overloads, adds_method, cast,
    cast_argument, choose, collects, has_method, ordered_ids, to_text,
};
use rustgroovy_stdlib::{call_method, get_property};

use crate::exec::is_unsupported;
use crate::java_collections::adds_to_kind;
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
        match self.java_class(receiver) {
            Some(class) => self.call_java_as(receiver, class, name, start),
            None => Ok(None),
        }
    }

    /// Calls a method of a Java interface on an object that was made from a
    /// closure, or returns `None` if the interface does not have it.
    pub(crate) fn call_java_proxy(
        &mut self,
        proxy: Value,
        interface: Class,
        name: &str,
        start: usize,
    ) -> Result<Option<Value>> {
        if self.jvm().methods(interface, name)?.is_empty() {
            return Ok(None);
        }
        self.call_java_as(proxy, interface, name, start)
    }

    fn call_java_as(
        &mut self,
        receiver: Value,
        class: Class,
        name: &str,
        start: usize,
    ) -> Result<Option<Value>> {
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
            let heap = &self.state.heap;
            if !is_static && let Some(kind) = heap.java_collection(receiver) {
                return match has_method(heap, receiver, name, &args)
                    || adds_to_kind(heap, kind, name, &args)
                {
                    true => self
                        .call_on_collection(receiver, kind, name, &args)
                        .map(Some),
                    false => Ok(None),
                };
            }
            if is_static || has_method(heap, receiver, name, &args) {
                return call_method(self, receiver, name, &args).map(Some);
            }
            return Ok(None);
        };
        if !is_static && let Some(kind) = self.state.heap.java_collection(receiver) {
            let class = class.name();
            if (name, &args[..]) == ("toString", &[]) {
                // Which of them Groovy calls depends on the class that declares it.
                let text = self.run_java(&java, method, receiver, start)?;
                self.keep(text);
                if to_text(self, text)? != to_text(self, receiver)? {
                    return self.refuse(&format!("{class}.toString(), which Groovy has as well"));
                }
                return Ok(Some(text));
            }
            let added = added_overloads(&self.state.heap, receiver, name, &args);
            let Some(mut added) = added else {
                return self.refuse(&format!("{class}.{name}(), which Groovy has as well"));
            };
            // The method of the class hides one with the same parameters.
            added.retain(|params| *params != method.params);
            let params: Vec<&[Class]> = std::iter::once(&method.params)
                .chain(&added)
                .map(|params| &params[..])
                .collect();
            return match choose(&params, &self.java_arguments(start)) {
                Choice::Method(0) => self.run_java(&java, method, receiver, start),
                Choice::Method(_) => self.call_on_collection(receiver, kind, name, &args),
                _ => self.refuse(&format!("{class}.{name}(), which Groovy has as well")),
            }
            .map(Some);
        }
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

    /// Calls a static method of an interface that exists here as well, or returns
    /// `None` if Java does not have it.
    pub(crate) fn call_java_interface(
        &mut self,
        interface: Class,
        name: &str,
        start: usize,
    ) -> Result<Option<Value>> {
        let methods = self.jvm().methods(interface, name)?;
        if !methods.iter().any(|method| method.is_static) {
            return Ok(None);
        }
        self.call_java_as(Value::Class(interface), interface, name, start)
    }

    /// See [`Host::copy_java`].
    pub(crate) fn copy_collection(&mut self, collection: Value) -> Result<Value> {
        let (class, param) = match self.state.heap.java_collection(collection) {
            Some(Class::Map) => (Class::LinkedHashMap, Class::Map),
            Some(Class::Set) => (Class::LinkedHashSet, Class::Collection),
            _ => (Class::ArrayList, Class::Collection),
        };
        let java = self.jvm();
        let constructors = java.methods(class, "")?;
        let mut constructors = constructors.iter();
        let constructor = constructors
            .find(|constructor| constructor.params == [param])
            .expect("every collection has this constructor");
        let copy = self.with_args(&[collection], |this, start| {
            this.run_java(&java, constructor, Value::Null, start)
        })?;
        self.keep(copy);
        if class == Class::LinkedHashMap
            && let Some(table) = self.state.heap.table_mut(copy)
        {
            table.is_copy = true;
        }
        Ok(copy)
    }

    /// `new Class(args)`. The arguments are on the stack from `start` on.
    pub(crate) fn construct_java(&mut self, class: Class, start: usize) -> Result<Value> {
        let java = self.jvm();
        let constructors = java.methods(class, "")?;
        let constructors: Vec<_> = constructors.iter().collect();
        match self.choose_java(&constructors, start)? {
            Some(constructor) => self.run_java(&java, constructor, Value::Null, start),
            None if let Some(empty) = self.named_arguments(&constructors, start) => {
                let map = self.stack[start];
                let object = self.run_java(&java, empty, Value::Null, start + 1)?;
                self.stack.push(object);
                for id in ordered_ids(self, map) {
                    let table = self.state.heap.table(map);
                    let entry = table.and_then(|table| table.key(id).zip(table.value(id)));
                    if let Some((key, value)) = entry {
                        let name = to_text(self, key)?.to_output();
                        self.write_property(object, &name, value)?;
                    }
                }
                Ok(object)
            }
            None => {
                let class = class.name();
                self.refuse(&format!("creating objects of {class} from these arguments"))
            }
        }
    }

    /// The constructor without parameters if the only argument is a map with the
    /// values of properties.
    fn named_arguments<'m>(&self, constructors: &[&'m Method], start: usize) -> Option<&'m Method> {
        let is_map = match self.stack[start..] {
            [map] => matches!(self.state.heap.object(map), Some(Object::Map(_))),
            _ => false,
        };
        let mut constructors = constructors.iter().copied();
        let empty = constructors.find(|method| method.params.is_empty() && !method.is_hidden);
        empty.filter(|_| is_map)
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
        let mut params: Vec<_> = methods.iter().map(|method| method.params.clone()).collect();
        let args = self.java_arguments(start);
        let java = self.jvm();
        for (index, arg) in args.iter().enumerate() {
            let Some(class) = arg.class else { continue };
            for param in params.iter_mut().filter_map(|params| params.get_mut(index)) {
                if java.is_only_there(*param, class)? {
                    // Such as `java.lang.reflect.Type`.
                    if class == Class::Class {
                        *param = Class::Object;
                        continue;
                    }
                    let (class, param) = (class.name(), param.name());
                    return self.refuse(&format!("passing objects of {class} to Java as {param}"));
                }
            }
        }
        let params: Vec<&[Class]> = params.iter().map(|params| &params[..]).collect();
        match choose(&params, &args) {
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
            if matches!(value, Value::Class(_))
                && let Some(param) = param
                && java.is_only_there(param, Class::Class)?
            {
                continue;
            }
            self.stack[start + index] = cast_argument(self, value, param.unwrap_or(Class::Object))?;
        }
        let args = self.args(start);
        let heap = &mut self.state.heap;
        let mut reply = java.call(heap, method, receiver, &args, rest, &mut *self.out)?;
        loop {
            let call = match reply {
                Reply::Value(value) => return Ok(value),
                Reply::Called(call) => call,
            };
            let top = self.stack.len();
            let result = match self.call_from_java(&call) {
                Err(fault) if is_unsupported(&fault) => return Err(fault),
                Err(fault) => Err((self.exception(&fault)?, fault)),
                Ok(value) => Ok(value),
            };
            reply = java.answer(&mut self.state.heap, result, &mut *self.out)?;
            self.stack.truncate(top);
        }
    }

    fn call_from_java(&mut self, call: &Callback) -> Result<Value> {
        let closure = match (&call.name[..], &call.args[..]) {
            ("equals", [_]) | ("toString", []) => {
                return self.invoke(call.closure, &call.name, &call.args);
            }
            _ => call.closure.as_proxy(&self.state.heap),
        };
        let closure = closure.map_or(call.closure, |(_, closure)| closure);
        let result = self.call(closure, &call.args)?;
        self.keep(result);
        match call.returns {
            Returned::Void => Ok(Value::Null),
            Returned::Any => Ok(result),
            Returned::Converted(class) => cast(self, result, class),
        }
    }

    /// Reads a property of a Java class or object.
    pub(crate) fn read_java(&mut self, receiver: Value, class: Class, name: &str) -> Result<Value> {
        let is_static = matches!(receiver, Value::Class(_));
        let kind = match is_static {
            true => None,
            false => self.state.heap.java_collection(receiver),
        };
        if kind.is_some() && name == "properties" {
            return self.refuse_java_property(class, name);
        }
        if kind == Some(Class::Map) {
            let key = self.state.heap.string(name);
            return self.invoke(receiver, "get", &[key]);
        }
        if name == "class" {
            let of_class = Value::Class(Class::Class);
            return Ok(if is_static {
                of_class
            } else {
                Value::Class(class)
            });
        }
        let java = self.jvm();
        let property = java.property(class, name, is_static)?;
        let Some(found) = property.getter.as_ref().or(property.reader.as_ref()) else {
            if is_static && matches!(name, "name" | "simpleName") {
                return get_property(self, receiver, name);
            }
            if kind.is_some() {
                return rustgroovy_stdlib::property_of_items(self, receiver, name);
            }
            return self.refuse_java_property(class, name);
        };
        self.use_member(&java, class, name, found, receiver, &[])
    }

    /// Sets a property of a Java class or object.
    pub(crate) fn write_java(
        &mut self,
        receiver: Value,
        class: Class,
        name: &str,
        value: Value,
    ) -> Result<()> {
        let is_static = matches!(receiver, Value::Class(_));
        if !is_static && self.state.heap.java_collection(receiver) == Some(Class::Map) {
            let key = self.state.heap.string(name);
            self.invoke(receiver, "put", &[key, value])?;
            return Ok(());
        }
        let java = self.jvm();
        let property = java.property(class, name, is_static)?;
        if let Some(setter) = &property.setter {
            let setters = java.methods(class, setter)?;
            let mut single = setters
                .iter()
                .filter(|method| method.params.len() == 1 && (method.is_static || !is_static));
            // Groovy only converts the value if there is no other setter.
            let value = match (single.next(), single.next()) {
                (Some(setter), None) => cast(self, value, setter.params[0])?,
                _ => value,
            };
            let set = self.with_args(&[value], |this, start| {
                this.call_java(receiver, setter, start)
            })?;
            return match set {
                Some(_) => Ok(()),
                None => self.refuse_java_property(class, name),
            };
        }
        match &property.writer {
            Some(writer) if !writer.is_hidden && !property.is_final => {
                let value = cast(self, value, writer.params[0])?;
                self.use_member(&java, class, name, writer, receiver, &[value])?;
                Ok(())
            }
            None if property.getter.is_none() => self.refuse_java_property(class, name),
            Some(writer) if writer.is_hidden => self.refuse_java_property(class, name),
            _ => {
                let class = class.name();
                Err(Fault::exception(
                    "groovy.lang.ReadOnlyPropertyException",
                    format!("Cannot set read-only property: {name} for class: {class}"),
                ))
            }
        }
    }

    /// Reads a public field of a Java object, or sets it.
    pub(crate) fn java_attribute(
        &mut self,
        object: Value,
        class: Class,
        name: &str,
        value: Option<Value>,
    ) -> Result<Value> {
        let java = self.jvm();
        let is_static = matches!(object, Value::Class(_));
        let property = java.property(class, name, is_static)?;
        match (value, &property.reader, &property.writer) {
            (None, Some(reader), _) => self.use_member(&java, class, name, reader, object, &[]),
            (Some(value), _, Some(writer)) if !property.is_final => {
                let value = cast(self, value, writer.params[0])?;
                self.use_member(&java, class, name, writer, object, &[value])
            }
            _ => self.refuse_java_property(class, name),
        }
    }

    fn use_member(
        &mut self,
        java: &Jvm,
        class: Class,
        name: &str,
        member: &Method,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value> {
        if member.is_hidden {
            return self.refuse(&format!(
                "the property {}.{name}, which is not public",
                class.name()
            ));
        }
        let receiver = match member.is_static {
            true => Value::Null,
            false => receiver,
        };
        self.with_args(args, |this, start| {
            this.run_java(java, member, receiver, start)
        })
    }
}
