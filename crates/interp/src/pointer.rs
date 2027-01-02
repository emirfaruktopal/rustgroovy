//! Method closures: `object.&name` and `Class.&name`.

use rustgroovy_ast::Visibility;
use rustgroovy_diagnostics::Kind;
use rustgroovy_runtime::{
    Class, Fault, Result, Value, accepts_object, has_method, has_object_method, is_shared_method,
    is_virtual, items_of, method_params, static_method,
};
use rustgroovy_sema::hir;
use rustgroovy_stdlib::method_closure;

use crate::Interpreter;
use crate::call::param_classes;
use crate::object::{MethodRef, same_params, superclasses};

const MISSING_METHOD: &str = "groovy.lang.MissingMethodException";

impl Interpreter<'_> {
    /// `object.&name`
    pub(crate) fn method_pointer(&mut self, object: Value, name: &str) -> Result<Value> {
        if object == Value::Null {
            let message = format!("Cannot access method pointer for '{name}' on null object");
            return Err(Fault::null_pointer(message));
        }
        let methods = self.pointed_methods(object, name);
        let own = methods
            .iter()
            .map(|(method, is_unbound)| method.params.len() + usize::from(*is_unbound));
        let params = own
            .max()
            .unwrap_or(0)
            .max(self.added_param_count(object, name)?)
            .max(method_params(&self.state.heap, object, name));
        let Value::Class(class) = object else {
            return Ok(method_closure(self, object, name, false, params));
        };
        if class.is_interface() && class.index().is_some() && methods.is_empty() {
            return self.refuse("a method closure of a trait or of what an interface lacks");
        }
        let added = self.added_to_objects(class, name);
        let is_unbound = methods.iter().any(|(_, is_unbound)| *is_unbound)
            || added.is_some()
            || has_object_method(class, name)
            || self.has_category_method(name, class)?;
        let params = params.max(added.unwrap_or(0));
        Ok(method_closure(self, object, name, is_unbound, params))
    }

    /// Calls the closure `class.&name`. If no static method takes the
    /// arguments, the first one can be the object.
    pub(crate) fn call_pointed(
        &mut self,
        class: Class,
        name: &str,
        is_unbound: bool,
        args: &[Value],
    ) -> Result<Value> {
        let owner = Value::Class(class);
        let object = match args {
            [object, rest @ ..] if is_unbound && object.is(&self.state.heap, class) => {
                Some((*object, rest))
            }
            _ => None,
        };
        let (top, kept, casts) = (self.stack.len(), self.kept.len(), self.casts.len());
        let index = class.index();
        if index.is_some()
            && is_unbound
            && !args.is_empty()
            && has_method(&self.state.heap, owner, name, args)
            && self
                .pointed_methods(owner, name)
                .iter()
                .any(|(_, is_unbound)| *is_unbound)
        {
            return self.refuse("a method closure of a method that classes have too");
        }
        let fault = if object.is_some() && self.has_no_static(class, name, args) {
            None
        } else {
            let has_list = matches!(args, [list] if list.is(&self.state.heap, Class::List));
            let result = self.with_args(args, |this, start| match index {
                Some(index) if is_unbound || has_list => this.call_static(index, name, start),
                Some(_) => this.call_member(owner, name, start),
                None => this.call_direct(owner, name, start).map(Some),
            });
            match result {
                Ok(Some(value)) => return Ok(value),
                Ok(None) => None,
                Err(fault) => {
                    // Groovy does not tell a missing method from one that the
                    // static method of a script itself misses.
                    let can_go_on = self.is_missing_method(&fault)
                        || (index.is_none()
                            && matches!(*fault, Fault::Unsupported(_))
                            && !has_method(&self.state.heap, owner, name, args));
                    if !can_go_on {
                        return Err(fault);
                    }
                    self.stack.truncate(top);
                    self.kept.truncate(kept);
                    self.casts.truncate(casts);
                    Some(fault)
                }
            }
        };
        if let Some((object, rest)) = object
            && let Some(value) = self.call_unbound(class, object, name, rest)?
        {
            return Ok(value);
        }
        match index {
            Some(_) if class.is_interface() => {
                self.refuse("the message for a method closure of an interface")
            }
            Some(index) => self.with_args(args, |this, start| {
                Err(this.missing_in_own(index, false, name, start))
            }),
            None => match fault {
                Some(fault) => Err(fault),
                None => self.with_args(args, |this, start| this.call_direct(owner, name, start)),
            },
        }
    }

    /// Whether it is certain that a library class has no static method for a
    /// call.
    fn has_no_static(&self, class: Class, name: &str, args: &[Value]) -> bool {
        class.index().is_none()
            && self.state.java.is_none()
            && self.state.meta.is_empty()
            && self.categories.is_empty()
            && !static_method(class, name, args.len())
            && !has_method(&self.state.heap, Value::Class(class), name, args)
    }

    /// Calls a static method of a class if one takes the arguments and no
    /// method for its objects fits them better, as in Groovy.
    fn call_static(&mut self, index: usize, name: &str, start: usize) -> Result<Option<Value>> {
        let class = self.code(index).class;
        let owner = Value::Class(class);
        let declared = self.declared_methods(index, name);
        if declared.is_empty() || self.is_added_above(class, name) || self.is_in_category(name) {
            return self.call_member(owner, name, start);
        }
        match self.choose_declared(&declared, start)? {
            Some(at) if self.is_static(at) => {
                return self.call_member(owner, name, start);
            }
            Some(_) if !has_method(&self.state.heap, owner, name, &self.stack[start..]) => {
                return Ok(None);
            }
            Some(_) => return self.call_library(owner, name, start).map(Some),
            None => {}
        }
        if let &[list] = &self.stack[start..]
            && list.is(&self.state.heap, Class::List)
        {
            // The items of a single list can be the arguments.
            let items = items_of(self, list)?;
            let found = self.with_args(&items, |this, start| {
                match this.choose_declared(&declared, start)? {
                    Some(at) if this.is_static(at) => {
                        this.call_candidates(owner, &[at], false, name, start, true)
                    }
                    _ => Ok(None),
                }
            })?;
            if found.is_some() {
                return Ok(found);
            }
        }
        self.call_member(owner, name, start)
    }

    /// Whether `metaClass` added a method to the class or one above it.
    fn is_added_above(&self, class: Class, name: &str) -> bool {
        !self.state.meta.is_empty()
            && superclasses(class)
                .into_iter()
                .any(|above| self.is_added_to(above, name))
    }

    fn is_static(&self, (class, number): MethodRef) -> bool {
        self.code(class).methods[number].is_static
    }

    /// The best of these methods for the arguments.
    fn choose_declared(&self, methods: &[MethodRef], start: usize) -> Result<Option<MethodRef>> {
        let methods = self.in_order(methods, start);
        let functions = methods
            .iter()
            .map(|&(class, number)| &self.program.classes[class].methods[number].function);
        let chosen = self.choose_variant(functions, start, &[])?;
        Ok(chosen.map(|(number, _)| methods[number]))
    }

    /// Calls the method of `class` that fits the arguments best for one of its
    /// objects. It can be replaced in the class of the object, but what only
    /// that class has does not count.
    fn call_unbound(
        &mut self,
        class: Class,
        object: Value,
        name: &str,
        args: &[Value],
    ) -> Result<Option<Value>> {
        let heap = &self.state.heap;
        let own = object.class(heap).unwrap_or(Class::Object);
        let is_added = self.is_added_above(own, name);
        if is_added || self.has_own_meta_class(object) || self.is_in_category(name) {
            let mut above = superclasses(own).into_iter().skip(1);
            if own != class
                || self.has_own_meta_class(object)
                || above.any(|above| self.is_added_to(above, name))
            {
                return self.refuse("an added method in a method closure of another class");
            }
            let found = self.with_args(args, |this, start| {
                let has_own = |this: &Self| match class.index() {
                    Some(index) => !this.methods(index, name, false).own.is_empty(),
                    None => has_method(&this.state.heap, object, name, args),
                };
                match this.call_category(object, name, start)? {
                    None => this.call_added(object, name, start, &has_own),
                    found => Ok(found),
                }
            })?;
            if found.is_some() {
                return Ok(found);
            }
        }
        if let Some(index) = class.index() {
            let declared = self.declared_methods(index, name);
            if !declared.is_empty() {
                let methods = self.replacing_methods(index, &declared, object, name)?;
                let in_library = has_object_method(class, name);
                return self.with_args(args, |this, start| {
                    this.call_own(object, &methods, in_library, name, start)
                });
            }
        }
        let heap = &self.state.heap;
        if !accepts_object(class, heap, name, args) {
            return Ok(None);
        }
        if own != class && !self.is_same_in_subclass(class, object, name, args) {
            if own.is_java() {
                let found = self.with_args(args, |this, start| {
                    this.call_java_proxy(object, class, name, start)
                })?;
                if found.is_some() {
                    return Ok(found);
                }
            }
            return self.refuse("a method closure of a method that a subclass could have too");
        }
        self.with_args(args, |this, start| this.call_value(object, name, start))
            .map(Some)
    }

    /// Whether a call of a library method on an object of a subclass is the
    /// one that Groovy finds for the class.
    fn is_same_in_subclass(&self, class: Class, object: Value, name: &str, args: &[Value]) -> bool {
        let Some((index, _)) = self.own_class(object) else {
            return object.as_proxy(&self.state.heap).is_some()
                || is_shared_method(class, name, args.len());
        };
        match &self.methods(index, name, false).own[..] {
            [] => {
                let above = superclasses(self.code(index).class).into_iter();
                let mut library = above.filter(|above| above.index().is_none());
                library.all(|above| class.extends(above))
                    || is_shared_method(class, name, args.len())
            }
            [_] => is_virtual(class, &self.state.heap, name, args),
            _ => false,
        }
    }

    /// What objects of a subclass have for the methods that a class declares.
    fn replacing_methods(
        &mut self,
        index: usize,
        declared: &[MethodRef],
        object: Value,
        name: &str,
    ) -> Result<Vec<MethodRef>> {
        let Some((own, _)) = self.own_class(object) else {
            return self.refuse("a method closure for an object made from a closure or map");
        };
        let program = self.program;
        let method = |&(class, number): &MethodRef| &program.classes[class].methods[number];
        let variants = |function: &hir::Function| -> Vec<_> {
            let used = function.overloads.iter();
            used.map(|used| param_classes(&(function, &used[..])))
                .collect()
        };
        let known: Vec<_> = declared
            .iter()
            .flat_map(|at| variants(&method(at).function))
            .collect();
        let (fixed, _): (Vec<_>, Vec<_>) = declared
            .iter()
            .partition(|at| method(at).is_static || method(at).visibility == Visibility::Private);
        let sender = self.class.replace(index);
        let all = self.methods(own, name, false);
        self.class = sender;
        let mut found = Vec::new();
        for at in &all.own {
            let function = &method(at).function;
            if fixed
                .iter()
                .any(|fixed| same_params(&method(fixed).function, function))
            {
                continue;
            }
            let variants = variants(function);
            let shared = variants.iter().filter(|params| known.contains(params));
            match shared.count() {
                0 => {}
                count if count == variants.len() => found.push(*at),
                _ => return self.refuse("a method closure of a method with other defaults"),
            }
        }
        found.extend(fixed);
        Ok(found)
    }

    fn is_missing_method(&self, fault: &Fault) -> bool {
        match fault {
            Fault::Exception { class, .. } => *class == MISSING_METHOD,
            Fault::Located(diagnostic) => {
                matches!(diagnostic.kind(), Kind::Exception { class, .. } if class == MISSING_METHOD)
            }
            Fault::Thrown(value, _) => Class::named(MISSING_METHOD)
                .is_some_and(|missing| value.is(&self.state.heap, missing)),
            Fault::Unsupported(_) => false,
        }
    }
}
