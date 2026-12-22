//! Objects of an interface that call a closure, which Java calls proxies.

use rustgroovy_diagnostics::{Kind, Span};
use rustgroovy_runtime::{
    Argument, Choice, Class, Fault, Host, Result, Value, capitalized, cast, choose, identity,
    to_text,
};
use rustgroovy_sema::hir::{self, Action, Returns};
use rustgroovy_stdlib::call_method;

use crate::object::superclasses;
use crate::{Interpreter, at};

/// An abstract method of an interface.
pub(crate) struct Demand {
    name: String,
    params: Vec<Class>,
    returns: Returns,
}

impl Interpreter<'_> {
    /// Calls the only abstract method of an interface.
    #[inline(never)]
    pub(crate) fn call_functional(
        &mut self,
        call: &hir::FunctionalCall,
        span: Span,
    ) -> Result<Value> {
        let object = self.eval(&call.object)?;
        let top = self.stack.len();
        self.stack.push(object);
        self.push_all(&call.args)?;
        if object == Value::Null {
            // Java reports this with the name of the variable.
            return Err(at(span)(Fault::unsupported("calling null")));
        }
        for (index, class) in call.params.iter().enumerate() {
            let place = top + 1 + index;
            let arg = self.stack[place];
            self.stack[place] = cast(self, arg, *class).map_err(at(span))?;
        }
        let result = self.call_value(object, &call.name, top + 1);
        self.stack.truncate(top);
        result.map_err(at(span))
    }

    /// What the choice of a method depends on in an argument.
    pub(crate) fn argument(&self, value: Value) -> Argument {
        let heap = &self.state.heap;
        if !matches!(value, Value::Object(_)) {
            return value.class(heap).into();
        }
        let function = value
            .as_closure(heap)
            .and_then(|closure| match closure.kind {
                rustgroovy_runtime::ClosureKind::Code { index, .. } => {
                    Some(&self.program.closures[index].function)
                }
                _ => None,
            });
        Argument {
            class: value.class(heap),
            params: match function.map(|function| &function.overloads[..]) {
                Some([only]) => Some(only.len()),
                _ => None,
            },
        }
    }

    /// The abstract methods of an interface.
    pub(crate) fn demands(&self, interface: Class) -> Vec<Demand> {
        let mut demands: Vec<Demand> = Vec::new();
        let mut add = |demand: Demand| {
            let known = demands
                .iter()
                .any(|other| other.name == demand.name && other.params == demand.params);
            let of_object = matches!(&demand.name[..], "equals" | "hashCode" | "toString");
            if !known && !of_object {
                demands.push(demand);
            }
        };
        for class in superclasses(interface) {
            if let Some(index) = class.index() {
                for method in &self.code(index).methods {
                    let function = &method.function;
                    if method.action == Action::Abstract {
                        add(Demand {
                            name: function.name.clone(),
                            params: function.params.iter().map(|param| param.class).collect(),
                            returns: function.returns,
                        });
                    }
                }
                continue;
            }
            for (name, params) in class.definition().iter().flat_map(|d| &d.members) {
                add(Demand {
                    name: (*name).to_owned(),
                    params: vec![Class::Object; params.len()],
                    returns: match *name {
                        "compare" => Returns::Value(Class::PrimitiveInt),
                        "test" | "hasNext" => Returns::Value(Class::PrimitiveBoolean),
                        "run" | "accept" | "close" => Returns::Void,
                        _ => Returns::Value(Class::Object),
                    },
                });
            }
        }
        if let Some(index) = interface.index() {
            // Interfaces can implement what those above them demand.
            demands.retain(|demand| {
                !self
                    .methods(index, &demand.name, false)
                    .own
                    .iter()
                    .any(|&(class, method)| {
                        let params = &self.code(class).methods[method].function.params;
                        params
                            .iter()
                            .map(|p| p.class)
                            .eq(demand.params.iter().copied())
                    })
            });
        }
        demands
    }

    /// Calls a method that the interface of a proxy has, or returns `None`.
    pub(crate) fn call_proxy(
        &mut self,
        proxy: Value,
        interface: Class,
        closure: Value,
        name: &str,
        start: usize,
    ) -> Result<Option<Value>> {
        let mut demands = self.demands(interface);
        demands.retain(|demand| demand.name == name);
        let params: Vec<&[Class]> = demands.iter().map(|demand| &demand.params[..]).collect();
        let args: Vec<_> = self.stack[start..]
            .iter()
            .map(|arg| self.argument(*arg))
            .collect();
        let chosen = match choose(&params, &args) {
            Choice::Method(index) => Some(&demands[index]),
            Choice::None => None,
            Choice::Ambiguous => {
                return self.refuse("calls that several methods accept equally well");
            }
        };
        let defaults = match interface.index() {
            Some(index) => self.methods(index, name, false).own.clone(),
            None => Vec::new(),
        };
        let Some(demand) = chosen else {
            return self.call_candidates(proxy, &defaults, true, name, start, false);
        };
        let functions = defaults
            .iter()
            .map(|&(class, method)| &self.program.classes[class].methods[method].function);
        if self.choose_variant(functions, start, &[])?.is_some() {
            return self.refuse("overloading an abstract method that a closure implements");
        }
        let args = self.args(start);
        self.call_demand(demand, closure, &args).map(Some)
    }

    /// Calls the closure behind a proxy for an abstract method.
    pub(crate) fn call_demand(
        &mut self,
        demand: &Demand,
        closure: Value,
        args: &[Value],
    ) -> Result<Value> {
        if args.len() > demand.params.len()
            || demand
                .params
                .last()
                .is_some_and(|last| last.element().is_some())
        {
            return self.refuse("a closure for a method with a variable number of parameters");
        }
        let mut converted = Vec::new();
        for (index, class) in demand.params.iter().enumerate() {
            let arg = args.get(index).copied().unwrap_or(Value::Null);
            let arg = cast(self, arg, *class)?;
            self.keep(arg);
            converted.push(arg);
        }
        let result = match self.call(closure, &converted) {
            Err(fault) if self.is_checked(&fault) => {
                return self.refuse("a checked exception from an object made from a closure");
            }
            result => result?,
        };
        self.keep(result);
        match demand.returns {
            Returns::Void => Ok(Value::Null),
            Returns::Value(class) => cast(self, result, class),
        }
    }

    /// Calls a method that every proxy has.
    pub(crate) fn call_any_proxy(
        &mut self,
        proxy: Value,
        name: &str,
        start: usize,
    ) -> Result<Value> {
        let args = self.args(start);
        match (name, &args[..]) {
            ("is", &[other]) => Ok(Value::Boolean(proxy == other)),
            ("equals", &[other]) => {
                rustgroovy_runtime::java_equals(self, proxy, other).map(Value::Boolean)
            }
            ("hashCode", []) => Ok(Value::Integer(identity(proxy))),
            ("toString", []) => {
                let text = to_text(self, proxy)?;
                Ok(self.state.heap.string(text))
            }
            ("with" | "tap", [_]) => call_method(self, proxy, name, &args),
            _ => self.refuse(&format!(
                "the method {name}() of an object made from a closure"
            )),
        }
    }

    /// Reads a property of a proxy, for which its interface has a method.
    pub(crate) fn read_proxy(
        &mut self,
        proxy: Value,
        (interface, closure): (Class, Value),
        name: &str,
    ) -> Result<Value> {
        for prefix in ["get", "is"] {
            let getter = format!("{prefix}{}", capitalized(name));
            let top = self.stack.len();
            if let Some(value) = self.call_proxy(proxy, interface, closure, &getter, top)? {
                self.stack.truncate(top);
                return Ok(value);
            }
        }
        self.refuse(&format!(
            "the property {name} of an object made from a closure"
        ))
    }

    /// Whether Java demands that methods declare an exception.
    fn is_checked(&self, fault: &Fault) -> bool {
        let class = match fault {
            Fault::Exception { class, .. } => Class::named(class),
            Fault::Thrown(value, _) => value.class(&self.state.heap),
            Fault::Located(diagnostic) => match diagnostic.kind() {
                Kind::Exception { class, .. } => Class::named(class),
                _ => None,
            },
            Fault::Unsupported(_) => None,
        };
        let is = |class: Class, name| Class::named(name).is_some_and(|above| class.extends(above));
        class.is_some_and(|class| {
            !is(class, "java.lang.RuntimeException") && !is(class, "java.lang.Error")
        })
    }
}
