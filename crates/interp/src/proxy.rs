//! Objects of an interface that call a closure, which Java calls proxies.

use rustgroovy_diagnostics::Kind;
use rustgroovy_runtime::{
    Argument, Choice, Class, Fault, Host, Result, Value, capitalized, cast, choose, java_hash,
    to_text,
};
use rustgroovy_sema::hir::{Action, Returns};
use rustgroovy_stdlib::call_method;

use crate::Interpreter;
use crate::object::superclasses;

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
        object: Value,
        name: &str,
        params: &[Class],
        start: usize,
    ) -> Result<Value> {
        if object == Value::Null {
            // Java reports this with the name of the variable.
            return Err(Fault::unsupported("calling null"));
        }
        for (index, class) in params.iter().enumerate() {
            let arg = self.stack[start + index];
            self.stack[start + index] = cast(self, arg, *class)?;
        }
        self.call_value(object, name, start)
    }

    /// What the choice of a method depends on in the arguments from `start` on.
    pub(crate) fn arguments(&self, start: usize) -> Vec<Argument> {
        let args = self.stack[start..].iter().enumerate();
        args.map(|(index, arg)| {
            let casts = self.casts.iter();
            let mut casts =
                casts.filter(|(at, class)| *at == start + index && !class.is_abstract());
            match casts.next() {
                Some((_, class)) => Some(*class).into(),
                None => self.argument(*arg),
            }
        })
        .collect()
    }

    /// Refuses casts whose class `arguments` does not tell.
    pub(crate) fn check_casts(&self, start: usize) -> Result<()> {
        let mut casts = self.casts.iter().filter(|(at, _)| *at >= start);
        if casts.any(|(_, class)| class.is_abstract()) {
            return self.refuse("a cast that chooses between several methods");
        }
        Ok(())
    }

    /// Chooses among methods with these parameters for the arguments from
    /// `start` on.
    pub(crate) fn choose(&self, params: &[&[Class]], start: usize) -> Result<Choice> {
        if params.len() > 1 {
            self.check_casts(start)?;
        }
        let choice = self.choose_for(params, &self.arguments(start))?;
        if let Choice::Method(index) = choice
            && self.has_casts(start)
        {
            let mut given = params[index].iter().zip(&self.stack[start..]);
            if given.any(|(param, arg)| param.is_primitive() && *arg == Value::Null) {
                return self.refuse("a cast of null for a parameter of a primitive type");
            }
        }
        Ok(choice)
    }

    /// Like [`choose`], but asks Java about its classes among the parameters.
    fn choose_for(&self, methods: &[&[Class]], args: &[Argument]) -> Result<Choice> {
        let mut known: Vec<Vec<Class>> = Vec::new();
        for (index, params) in methods.iter().enumerate() {
            if let Some(item) = params.last().and_then(|last| last.element()) {
                for class in args
                    .iter()
                    .skip(params.len() - 1)
                    .filter_map(|arg| arg.class)
                {
                    if !class.extends(item) && self.is_subclass(class, item)? {
                        let (class, item) = (class.name(), item.name());
                        return self.refuse(&format!("collecting {class} in an array of {item}"));
                    }
                }
            }
            for (at, (param, arg)) in params.iter().zip(args).enumerate() {
                let Some(class) = arg.class else { continue };
                if class.extends(*param) || !self.is_subclass(class, *param)? {
                    continue;
                }
                // How close the class is to the parameter is not known here.
                if methods
                    .iter()
                    .filter(|other| other.len() == params.len())
                    .count()
                    > 1
                {
                    let (class, param) = (class.name(), param.name());
                    return self.refuse(&format!(
                        "choosing between methods for {class} if one takes {param}"
                    ));
                }
                if known.is_empty() {
                    known = methods.iter().map(|params| params.to_vec()).collect();
                }
                known[index][at] = Class::Object;
            }
        }
        if known.is_empty() {
            return Ok(choose(methods, args));
        }
        let known: Vec<&[Class]> = known.iter().map(|params| &params[..]).collect();
        Ok(choose(&known, args))
    }

    /// Makes a call with arguments from `start` on, some of which are written as
    /// casts.
    #[inline(always)]
    pub(crate) fn with_casts(
        &mut self,
        casts: &[(usize, Class)],
        start: usize,
        call: impl FnOnce(&mut Self) -> Result<Value>,
    ) -> Result<Value> {
        if casts.is_empty() {
            return call(self);
        }
        let count = self.casts.len();
        let casts = casts.iter().map(|&(index, class)| (start + index, class));
        self.casts.extend(casts);
        let result = call(self);
        self.casts.truncate(count);
        result
    }

    /// Whether an argument from `start` on is written as a cast.
    pub(crate) fn has_casts(&self, start: usize) -> bool {
        self.casts.iter().any(|(at, _)| *at >= start)
    }

    /// Makes the values of the arguments from `start` on decide instead of
    /// their casts. Returns whether that changes anything.
    pub(crate) fn drop_casts(&mut self, start: usize) -> bool {
        let count = self.casts.len();
        self.casts.retain(|(at, _)| *at < start);
        self.casts.len() < count
    }

    /// Keeps the casts of arguments that were copied to another place.
    pub(crate) fn copy_casts(&mut self, from: usize, to: usize) {
        for index in 0..self.casts.len() {
            let (at, class) = self.casts[index];
            if (from..to).contains(&at) {
                self.casts.push((to + at - from, class));
            }
        }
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
        if interface.is_java() {
            return self.call_java_proxy(proxy, interface, name, start);
        }
        let mut demands = self.demands(interface);
        demands.retain(|demand| demand.name == name);
        let params: Vec<&[Class]> = demands.iter().map(|demand| &demand.params[..]).collect();
        let args: Vec<_> = self.stack[start..]
            .iter()
            .map(|arg| self.argument(*arg))
            .collect();
        let chosen = match self.choose_for(&params, &args)? {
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
            ("hashCode", []) => java_hash(self, proxy).map(Value::Integer),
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
