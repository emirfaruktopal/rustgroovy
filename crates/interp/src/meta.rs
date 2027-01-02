//! What scripts add to classes and objects through `metaClass`, as Groovy's
//! `ExpandoMetaClass` does. Where Groovy's result depends on when it first
//! used the metaclass of a class, the change is refused.

use std::collections::{HashMap, HashSet};

use rustgroovy_ast::Visibility;
use rustgroovy_runtime::{
    Class, ClosureKind, Handle, Heap, Object, Result, Value, capitalized, cast, decapitalized,
    has_method, is_library_name, items_of, library_overloads, other_spelling, static_method,
};
use rustgroovy_sema::hir;

use crate::Interpreter;
use crate::call::{Target, param_classes, sorted_by};
use crate::object::superclasses;

/// Methods that this implementation calls on its own, or that Groovy finds
/// in other ways. Changing them would not change those calls.
pub(crate) const FIXED: &[&str] = &[
    "and",
    "asBoolean",
    "asType",
    "bitwiseNegate",
    "call",
    "close",
    "compareTo",
    "constructor",
    "div",
    "doCall",
    "equals",
    "get",
    "getAt",
    "getClass",
    "getKey",
    "getLocalizedMessage",
    "getMessage",
    "getMetaClass",
    "getProperty",
    "getValue",
    "hashCode",
    "hasNext",
    "intdiv",
    "invokeMethod",
    "isCase",
    "iterator",
    "leftShift",
    "methodMissing",
    "minus",
    "mod",
    "multiply",
    "negative",
    "next",
    "or",
    "plus",
    "positive",
    "power",
    "previous",
    "propertyMissing",
    "putAt",
    "remainder",
    "rightShift",
    "rightShiftUnsigned",
    "set",
    "setMetaClass",
    "setProperty",
    "toString",
    "xor",
];

/// What was added through `metaClass`.
#[derive(Debug, Default)]
pub(crate) struct Meta {
    classes: HashMap<Class, Added>,
    /// For an object also what was added to its class before. Groovy copies
    /// that when the object gets a metaclass of its own, and later additions
    /// to the class do not reach the object.
    objects: HashMap<Handle, Added>,
    /// The values of added properties that single objects set.
    values: HashMap<(Handle, String), Value>,
    /// The objects of a class that existed when its metaclass first changed.
    /// Groovy keeps their old metaclass, so they do not see what was added.
    older: HashMap<Class, HashSet<Handle>>,
    /// The names of all added methods.
    names: HashSet<String>,
    /// The names of added methods that some class of a library has too.
    in_library: HashSet<String>,
}

/// What was added to one class or object.
#[derive(Debug, Default, Clone)]
struct Added {
    /// Closures by name. One with the same parameters replaces another.
    methods: HashMap<String, Vec<Variant>>,
    statics: HashMap<String, Vec<Variant>>,
    /// Those of both kinds, which objects can call.
    callable: HashMap<String, Vec<Variant>>,
    /// Properties and the values that objects start with.
    properties: HashMap<String, Value>,
    /// The closures that read properties, by the names of the properties. Of a
    /// value, `getName` and `isName`, Groovy reads what was added last.
    getters: HashMap<String, Value>,
    static_getters: HashMap<String, Value>,
    /// Those of both kinds. Only objects of subclasses use static accessors
    /// as properties.
    inherited_getters: HashMap<String, Value>,
    /// The closures that set static properties. The one added last is used.
    static_setters: HashMap<String, Value>,
}

/// An added closure for one of the numbers of arguments that it accepts.
#[derive(Debug, Clone, Copy)]
struct Variant {
    closure: Value,
    /// Its number among the overloads of the closure.
    number: usize,
    /// Whether the class has a private method with the same parameters. Calls
    /// use that, but properties are still set with this one.
    is_hidden: bool,
}

/// The added closures that calls of `name` can use.
fn visible(methods: &HashMap<String, Vec<Variant>>, name: &str) -> Option<Vec<Variant>> {
    let variants = methods.get(name)?.iter().copied();
    let visible: Vec<_> = variants.filter(|variant| !variant.is_hidden).collect();
    (!visible.is_empty()).then_some(visible)
}

impl Added {
    /// What an object of the class gets for a metaclass of its own. There,
    /// static methods are like any others, but a static `isName` reads no
    /// property, and private methods hide nothing that was added before.
    fn for_object(&self) -> Self {
        let mut added = Self {
            methods: self.callable.clone(),
            ..self.clone()
        };
        let lists = added
            .methods
            .values_mut()
            .chain(added.callable.values_mut());
        for variant in lists.flatten() {
            variant.is_hidden = false;
        }
        for (property, getter) in &self.inherited_getters {
            let statics = self.statics.get(&format!("get{}", capitalized(property)));
            if statics.is_some_and(|variants| variants.iter().any(|v| v.closure == *getter)) {
                added.getters.insert(property.clone(), *getter);
            }
        }
        added
    }
}

impl Meta {
    pub(crate) fn is_empty(&self) -> bool {
        self.classes.is_empty() && self.objects.is_empty()
    }

    /// The values that must stay alive.
    pub(crate) fn values(&self) -> impl Iterator<Item = Value> + '_ {
        let added = self.classes.values().chain(self.objects.values());
        let added = added.flat_map(|added| {
            let closures = added.methods.values().chain(added.statics.values());
            let closures = closures.chain(added.callable.values());
            let accessors = added.getters.values().chain(added.static_getters.values());
            let accessors = accessors.chain(added.inherited_getters.values());
            let accessors = accessors.chain(added.static_setters.values());
            closures
                .flatten()
                .map(|variant| &variant.closure)
                .chain(added.properties.values())
                .chain(accessors)
        });
        added.chain(self.values.values()).copied()
    }
}

impl Interpreter<'_> {
    /// `value.metaClass`
    pub(crate) fn meta_class(&mut self, target: Value) -> Result<Value> {
        let fits = match target {
            Value::Class(class) => {
                !class.is_primitive() && !matches!(class, Class::Closure | Class::Script)
            }
            _ => self.own_class(target).is_some(),
        };
        if !fits {
            return self.refuse("the metaclass of this value");
        }
        let is_static = false;
        let meta = Object::MetaClass { target, is_static };
        Ok(self.state.heap.allocate(meta))
    }

    /// Reads `metaClass.static`, the only property of a metaclass that is known.
    pub(crate) fn read_meta_class(&mut self, meta: Value, name: &str) -> Result<Value> {
        match self.state.heap.object(meta) {
            Some(&Object::MetaClass {
                target: target @ Value::Class(_),
                is_static: false,
            }) if name == "static" => {
                let is_static = true;
                let meta = Object::MetaClass { target, is_static };
                Ok(self.state.heap.allocate(meta))
            }
            _ => self.refuse(&format!("reading {name} of a metaclass")),
        }
    }

    /// `metaClass.name = value`: adds a method if the value is a closure, or
    /// else a property.
    pub(crate) fn add_to_meta_class(
        &mut self,
        meta: Value,
        name: &str,
        value: Value,
    ) -> Result<()> {
        let Some(&Object::MetaClass { target, is_static }) = self.state.heap.object(meta) else {
            unreachable!("the receiver is a metaclass")
        };
        if FIXED.contains(&name) {
            return self.refuse(&format!("changing {name} through metaClass"));
        }
        let program = self.program;
        let function = match value
            .as_closure(&self.state.heap)
            .map(|closure| &closure.kind)
        {
            Some(&ClosureKind::Code { index, .. }) => Some(&program.closures[index].function),
            Some(_) => return self.refuse("adding this kind of closure through metaClass"),
            None => None,
        };
        let is_class = matches!(target, Value::Class(_));
        if function.is_none() && (is_static || !is_class) {
            return self.refuse("adding a property with a value to this metaclass");
        }
        let state = &mut *self.state;
        // Objects that the static initializers make here see what is added.
        if let Value::Class(class @ Class::Defined(_)) = target
            && !state.meta.older.contains_key(&class)
        {
            let objects = state
                .heap
                .objects()
                .filter_map(|(handle, object)| match object {
                    Object::Instance(instance) if instance.class == class => Some(handle),
                    _ => None,
                });
            state.meta.older.insert(class, objects.collect());
        }
        if let Some((index, true)) = self.own_class(target) {
            self.initialize(index)?;
        }
        let private = self.private_params(target, name);
        let state = &mut *self.state;
        let added = match target {
            Value::Class(class) => state.meta.classes.entry(class).or_default(),
            Value::Object(handle) => {
                let class = target.class(&state.heap);
                let of_class = class.and_then(|class| state.meta.classes.get(&class));
                let objects = &mut state.meta.objects;
                objects
                    .entry(handle)
                    .or_insert_with(|| of_class.map(Added::for_object).unwrap_or_default())
            }
            _ => unreachable!("metaclasses belong to classes and objects"),
        };
        let Some(function) = function else {
            added.getters.remove(name);
            added.inherited_getters.remove(name);
            added.properties.insert(name.to_owned(), value);
            return Ok(());
        };
        if function.overloads.iter().any(Vec::is_empty)
            && let Some(property) = read_by(name)
        {
            let getters = if is_static {
                &mut added.static_getters
            } else {
                &mut added.getters
            };
            getters.insert(property.clone(), value);
            added.inherited_getters.insert(property, value);
        }
        if is_static
            && function.overloads.iter().any(|used| used.len() == 1)
            && let Some(property) = name.strip_prefix("set").and_then(property_of)
        {
            added.static_setters.insert(property, value);
        }
        state.meta.names.insert(name.to_owned());
        if is_library_name(name) {
            state.meta.in_library.insert(name.to_owned());
        }
        let methods = if is_static {
            &mut added.statics
        } else {
            &mut added.methods
        };
        let heap = &state.heap;
        for (methods, only_static) in [(methods, is_static), (&mut added.callable, false)] {
            let variants = methods.entry(name.to_owned()).or_default();
            for (number, used) in function.overloads.iter().enumerate() {
                let params = param_classes(&(function, used));
                variants.retain(|&old| param_classes(&target_of(heap, program, old)) != params);
                let is_hidden = private
                    .iter()
                    .any(|(is_static, own)| *own == params && (*is_static || !only_static));
                variants.push(Variant {
                    closure: value,
                    number,
                    is_hidden,
                });
            }
        }
        Ok(())
    }

    /// The parameter types of the private methods with this name that the class
    /// of a value declares, and whether they are static.
    fn private_params(&self, value: Value, name: &str) -> Vec<(bool, Vec<Class>)> {
        let Some((index, _)) = self.own_class(value) else {
            return Vec::new();
        };
        let methods = self.program.classes[index].methods.iter();
        methods
            .filter(|method| {
                method.function.name == name
                    && method.visibility == Visibility::Private
                    && !method.is_from_trait
            })
            .flat_map(|method| {
                let function = &method.function;
                let overloads = function.overloads.iter();
                overloads.map(|used| (method.is_static, param_classes(&(function, used))))
            })
            .collect()
    }

    /// Calls a method that was added for the receiver. Returns `None` if
    /// none was added, none takes the arguments, or the receiver has a method
    /// that fits them better. `has_own` tells whether it has such a method
    /// without `metaClass`.
    pub(crate) fn call_added(
        &mut self,
        receiver: Value,
        name: &str,
        start: usize,
        has_own: &dyn Fn(&Self) -> bool,
    ) -> Result<Option<Value>> {
        if self.state.meta.is_empty() {
            return Ok(None);
        }
        let is_static = matches!(receiver, Value::Class(_));
        let closures = self.find_added(receiver, is_static, has_own, |added, is_above| {
            if is_static {
                return visible(&added.statics, name);
            }
            // The own method comes before a static one of a superclass.
            if is_above && has_own(self) {
                visible(&added.methods, name)
            } else {
                visible(&added.callable, name)
            }
        })?;
        let Some(closures) = closures else {
            return Ok(None);
        };
        match self.choose_added(receiver, &closures, name, start)? {
            Some(closure) => self.run_added(receiver, closure, start).map(Some),
            None => Ok(None),
        }
    }

    /// Whether the code that runs only uses an added method with this name for
    /// an object of class `index` if no declared one fits. So it is for objects
    /// of subclasses, but not in the code of interfaces and traits.
    pub(crate) fn passes_over_added(
        &self,
        receiver: Value,
        index: usize,
        name: &str,
    ) -> Result<bool> {
        if !self.state.meta.names.contains(name) {
            return Ok(false);
        }
        let Some(sender) = self.class.filter(|&sender| sender != index) else {
            return Ok(false);
        };
        let (sender, class) = (self.code(sender), self.code(index).class);
        if sender.class.is_interface()
            || !class.extends(sender.class)
            || sender.methods.iter().any(|method| method.is_from_trait)
        {
            return Ok(false);
        }
        let found = self.find_added(receiver, false, &|_| false, |added, is_above| {
            let visible = visible(&added.callable, name)?;
            (!is_above).then_some(visible)
        })?;
        if found.is_none() {
            return Ok(false);
        }
        let mut above = superclasses(class).into_iter().skip(1);
        if above.any(|class| self.is_added_to(class, name)) {
            return self.refuse_added_above();
        }
        Ok(true)
    }

    /// Refuses calls of private methods of a superclass if one that was added
    /// to that class fits better.
    pub(crate) fn check_added_beside_private(
        &self,
        receiver: Value,
        name: &str,
        start: usize,
    ) -> Result<()> {
        let class = self.class.map(|sender| self.code(sender).class);
        let added = class.and_then(|class| self.state.meta.classes.get(&class));
        if let Some(added) = added.and_then(|added| visible(&added.callable, name))
            && self.choose_added(receiver, &added, name, start)?.is_some()
        {
            return self.refuse_added_above();
        }
        Ok(())
    }

    /// Groovy's result depends on whether it used the class before.
    fn refuse_added_above<T>(&self) -> Result<T> {
        self.refuse("a member that metaClass added to a superclass and that the class has itself")
    }

    /// Whether a method was added to this very class.
    pub(crate) fn is_added_to(&self, class: Class, name: &str) -> bool {
        let added = self.state.meta.classes.get(&class);
        added.is_some_and(|added| visible(&added.callable, name).is_some())
    }

    /// The closure that fits the arguments best.
    fn choose_closure(&self, variants: &[Variant], start: usize) -> Result<Option<Value>> {
        let (program, heap) = (self.program, &self.state.heap);
        if let &[variant] = variants
            && let (function, _) = target_of(heap, program, variant)
            && self.only_variant(function, start).is_some()
        {
            return Ok(Some(variant.closure));
        }
        let targets = variants.iter().map(|&v| target_of(heap, program, v));
        let chosen = self.choose_target(targets, start, &[])?;
        Ok(chosen.map(|number| variants[number].closure))
    }

    /// The added method that fits the arguments best, unless the receiver has
    /// a better one without `metaClass`.
    fn choose_added(
        &self,
        receiver: Value,
        added: &[Variant],
        name: &str,
        start: usize,
    ) -> Result<Option<Value>> {
        let (program, heap) = (self.program, &self.state.heap);
        let in_library = self.state.meta.in_library.contains(name);
        let class = self.own_class(receiver);
        let own = class.map(|(index, is_class)| self.look_up(index, name, is_class, true));
        let own = own.as_ref().map_or(&[][..], |methods| &methods.own);
        if own.is_empty() && !in_library {
            return self.choose_closure(added, start);
        }
        // Traits call their own private methods whenever they accept the
        // arguments.
        let of_trait = own.iter().filter_map(|&(index, method)| {
            let method = &program.classes[index].methods[method];
            let is_hidden = method.visibility == Visibility::Private
                && method.is_from_trait
                && self.class == Some(index);
            is_hidden.then_some(&method.function)
        });
        if of_trait.clone().next().is_some() && self.choose_variant(of_trait, start, &[])?.is_some()
        {
            return Ok(None);
        }
        let args = &self.stack[start..];
        let mut methods: Vec<_> = added
            .iter()
            .map(|&variant| (0, Some(variant.closure), target_of(heap, program, variant)))
            .collect();
        let replaced: Vec<_> = methods
            .iter()
            .map(|(.., target)| param_classes(target))
            .collect();
        for (at, &(index, method)) in own.iter().enumerate() {
            let function = &program.classes[index].methods[method].function;
            let level = if class.is_some_and(|(own, _)| own == index) {
                0
            } else {
                at + 1
            };
            let targets = function.overloads.iter().map(|used| (function, &used[..]));
            let kept = targets.filter(|target| !replaced.contains(&param_classes(target)));
            methods.extend(kept.map(|target| (level, None, target)));
        }
        // The order only matters for null. The methods of superclasses are first.
        if methods.len() > 1 && args.contains(&Value::Null) {
            methods.sort_by_cached_key(|&(level, _, (function, _))| {
                let used = function.overloads.last().map_or(&[][..], |used| used);
                (std::cmp::Reverse(level), sorted_by(&(function, used)))
            });
        }
        let library = match receiver.class(heap) {
            Some(class) if in_library => library_overloads(class, heap, name, args),
            _ => Some(Vec::new()),
        };
        let targets = methods.iter().map(|&(.., target)| target);
        let chosen = self.choose_target(targets, start, library.as_deref().unwrap_or(&[]))?;
        let Some(number) = chosen else {
            return Ok(None);
        };
        let Some(&(_, Some(closure), (function, used))) = methods.get(number) else {
            return Ok(None);
        };
        let is_unknown = match receiver {
            Value::Class(class) if static_method(class, name, args.len()) => true,
            _ => library.is_none() && has_method(heap, receiver, name, args),
        };
        let is_exact = || {
            used.len() == args.len()
                && used.iter().zip(args).all(|(&param, arg)| {
                    Some(function.params[param].class.boxed()) == arg.class(heap)
                })
        };
        if is_unknown && !is_exact() {
            return self.refuse(
                "a method that metaClass added and that Groovy also has with other parameter types",
            );
        }
        Ok(Some(closure))
    }

    /// The most parameters that a method with this name has that was added for
    /// an object or class.
    pub(crate) fn added_param_count(&self, receiver: Value, name: &str) -> Result<usize> {
        if self.state.meta.is_empty() {
            return Ok(0);
        }
        let is_static = matches!(receiver, Value::Class(_));
        let found = self.find_added(receiver, is_static, &|_| false, |added, _| {
            let methods = if is_static {
                &added.statics
            } else {
                &added.callable
            };
            visible(methods, name)
        })?;
        let variants = found.into_iter().flatten();
        let counts =
            variants.map(|variant| target_of(&self.state.heap, self.program, variant).1.len());
        Ok(counts.max().unwrap_or(0))
    }

    /// The most parameters, the object included, of the methods that were added
    /// to this very class for its objects.
    pub(crate) fn added_to_objects(&self, class: Class, name: &str) -> Option<usize> {
        let variants = visible(&self.state.meta.classes.get(&class)?.methods, name)?;
        let targets = variants
            .into_iter()
            .map(|variant| target_of(&self.state.heap, self.program, variant));
        targets.map(|(_, used)| used.len() + 1).max()
    }

    /// Whether an object has a metaclass of its own.
    pub(crate) fn has_own_meta_class(&self, object: Value) -> bool {
        matches!(object, Value::Object(handle) if self.state.meta.objects.contains_key(&handle))
    }

    /// The parameter types of the methods with this name that were added for an
    /// object, and the classes that they were added to.
    pub(crate) fn added_params(
        &self,
        receiver: Value,
        name: &str,
    ) -> Result<Vec<(Class, Vec<Class>)>> {
        let heap = &self.state.heap;
        if self.state.meta.is_empty() || matches!(receiver, Value::Class(_)) {
            return Ok(Vec::new());
        }
        let found = self.find_added(receiver, false, &|_| false, |added, is_above| {
            Some((visible(&added.callable, name)?, is_above))
        })?;
        let Some((added, is_above)) = found else {
            return Ok(Vec::new());
        };
        let class = receiver.class(heap).unwrap_or(Class::Object);
        let mut above = superclasses(class).into_iter().skip(1);
        let class = if is_above {
            above.find(|&class| self.is_added_to(class, name))
        } else {
            Some(class)
        };
        Ok(added
            .iter()
            .map(|&variant| {
                let params = param_classes(&target_of(heap, self.program, variant));
                (class.unwrap_or(Class::Object), params)
            })
            .collect())
    }

    /// Calls a method that was added for an object with the items of a single
    /// list as the arguments, if it fits them better than its own methods.
    /// Unlike for those, Groovy converts the items.
    pub(crate) fn call_added_unpacked(
        &mut self,
        receiver: Value,
        name: &str,
        start: usize,
    ) -> Result<Option<Value>> {
        let heap = &self.state.heap;
        let &[list] = &self.stack[start..] else {
            return Ok(None);
        };
        if self.state.meta.is_empty()
            || matches!(receiver, Value::Class(_))
            || !list.is(heap, Class::List)
        {
            return Ok(None);
        }
        let found = self.find_added(receiver, false, &|_| false, |added, is_above| {
            Some((visible(&added.callable, name)?, is_above))
        })?;
        let Some((closures, is_above)) = found else {
            return Ok(None);
        };
        if has_method(&self.state.heap, receiver, name, &[list]) {
            return Ok(None);
        }
        let items = items_of(self, list)?;
        self.with_args(&items, |this, start| {
            let chosen = this.choose_added(receiver, &closures, name, start)?;
            let Some(closure) = chosen else {
                return Ok(None);
            };
            if is_above {
                // Groovy only finds it if it did not use the class before.
                return this.refuse(
                    "a list as the arguments of a method that metaClass added to a superclass",
                );
            }
            this.run_added(receiver, closure, start).map(Some)
        })
    }

    fn run_added(&mut self, receiver: Value, closure: Value, start: usize) -> Result<Value> {
        let Some(mut closure) = closure.as_closure(&self.state.heap).cloned() else {
            unreachable!("only closures are added as methods")
        };
        closure.delegate = receiver;
        let closure = self.state.heap.allocate(Object::Closure(Box::new(closure)));
        self.kept.push(closure);
        self.call_closure(closure, start, "doCall")
    }

    /// Reads a property that was added for the receiver, or calls an added
    /// getter, also for `Name` if `name` was added. Returns `None` if neither
    /// was added.
    pub(crate) fn read_added(
        &mut self,
        receiver: Value,
        name: &str,
        has_own: &dyn Fn(&Self, &str) -> bool,
    ) -> Result<Option<Value>> {
        if self.state.meta.is_empty() || matches!(receiver, Value::Class(_)) {
            return Ok(None);
        }
        let other = other_spelling(name);
        let names = [Some(name), other.as_deref()].into_iter().flatten();
        let has_own = |this: &Self| names.clone().any(|name| has_own(this, name));
        let found = self.find_added(receiver, false, &has_own, |added, is_above| {
            names.clone().find_map(|name| {
                let inherited = added.inherited_getters.get(name);
                let getter = if inherited.is_some() && is_above && !has_own(self) {
                    inherited
                } else {
                    added.getters.get(name)
                };
                let getter = getter.map(|&closure| (closure, true));
                let found =
                    getter.or_else(|| added.properties.get(name).map(|&value| (value, false)));
                found.map(|(value, is_getter)| (name, value, is_getter))
            })
        })?;
        let (name, start) = match found {
            None => return Ok(None),
            Some((_, getter, true)) => {
                return self.run_added(receiver, getter, self.stack.len()).map(Some);
            }
            Some((name, value, false)) => (name, value),
        };
        let set = match receiver {
            Value::Object(handle) => self.state.meta.values.get(&(handle, name.to_owned())),
            _ => None,
        };
        Ok(Some(set.copied().unwrap_or(start)))
    }

    /// Reads a property of a class with a getter that `metaClass.static` added.
    /// Returns `None` if none was added.
    pub(crate) fn read_added_static(&mut self, class: Class, name: &str) -> Result<Option<Value>> {
        let other = other_spelling(name);
        let getter = self.find_added_static(
            class,
            |added| {
                let getters = &added.static_getters;
                getters.get(name).or_else(|| getters.get(other.as_deref()?))
            },
            |this, index, above| this.declares_static(index, above, name),
        )?;
        let Some(getter) = getter else {
            return Ok(None);
        };
        let start = self.stack.len();
        self.run_added(Value::Class(class), getter, start).map(Some)
    }

    /// Sets a property of a class with a setter that `metaClass.static` added.
    /// Returns `false` if none was added.
    pub(crate) fn write_added_static(
        &mut self,
        class: Class,
        name: &str,
        value: Value,
    ) -> Result<bool> {
        let setter = self.find_added_static(
            class,
            |added| added.static_setters.get(name),
            |this, index, above| {
                let method = format!("set{}", capitalized(name));
                let methods = this.methods(index, &method, true);
                let field = this.visible_field(index, name, true);
                field.is_some_and(|(class, ..)| class == above)
                    || methods.own.iter().any(|&(class, _)| class == above)
            },
        )?;
        let Some(setter) = setter else {
            return Ok(false);
        };
        let function = code(&self.state.heap, self.program, setter);
        let param = function.overloads.iter().find(|used| used.len() == 1);
        let param = param.map(|used| function.params[used[0]].class);
        let value = match param {
            Some(param) => cast(self, value, param)?,
            None => value,
        };
        let start = self.stack.len();
        self.stack.push(value);
        let result = self.run_added(Value::Class(class), setter, start);
        self.stack.truncate(start);
        result.map(|_| true)
    }

    /// Finds what `metaClass.static` added to a class. Refuses what it added to
    /// those above, unless a closer one declares the member itself.
    fn find_added_static<'m>(
        &'m self,
        class: Class,
        get: impl Fn(&'m Added) -> Option<&'m Value>,
        declares: impl Fn(&Self, usize, usize) -> bool,
    ) -> Result<Option<Value>> {
        let classes = &self.state.meta.classes;
        if classes.is_empty() {
            return Ok(None);
        }
        for above in superclasses(class) {
            if let Some(&found) = classes.get(&above).and_then(&get) {
                if above != class {
                    // Groovy's result depends on whether it used the class before.
                    return self.refuse(
                        "a static accessor that metaClass added to a superclass or interface",
                    );
                }
                return Ok(Some(found));
            }
            if let (Some(index), Some(above)) = (class.index(), above.index())
                && declares(self, index, above)
            {
                return Ok(None);
            }
        }
        Ok(None)
    }

    /// Whether `metaClass` added a getter for an object, or `metaClass.static`
    /// one for a class.
    pub(crate) fn has_added_getter(&self, receiver: Value, name: &str) -> Result<bool> {
        if self.state.meta.is_empty() {
            return Ok(false);
        }
        let found = match receiver {
            Value::Class(class) => self.find_added_static(
                class,
                |added| added.static_getters.get(name),
                |this, index, above| this.declares_static(index, above, name),
            )?,
            _ => self.find_added(receiver, false, &|_| false, |added, is_above| {
                if is_above {
                    added.inherited_getters.get(name).copied()
                } else {
                    added.getters.get(name).copied()
                }
            })?,
        };
        Ok(found.is_some())
    }

    /// Whether `metaClass` added a setter of a property for an object.
    pub(crate) fn has_added_setter(&self, receiver: Value, name: &str) -> Result<bool> {
        if self.state.meta.is_empty()
            || other_spelling(name).is_some()
            || matches!(receiver, Value::Class(_))
        {
            return Ok(false);
        }
        let setter = format!("set{}", capitalized(name));
        let found = self.find_added(receiver, false, &|_| false, |added, _| {
            added.callable.get(&setter).map(drop)
        })?;
        Ok(found.is_some())
    }

    /// Sets a property that was added for the receiver, or calls an added
    /// setter. Returns `false` if neither was added.
    pub(crate) fn write_added(
        &mut self,
        receiver: Value,
        name: &str,
        value: Value,
        has_own: &dyn Fn(&Self) -> bool,
    ) -> Result<bool> {
        if self.state.meta.is_empty() || matches!(receiver, Value::Class(_)) {
            return Ok(false);
        }
        // `setName` belongs to `name` and is not called for `Name`.
        if other_spelling(name).is_none() {
            let setter = format!("set{}", capitalized(name));
            let closures = self.find_added(receiver, false, has_own, |added, is_above| {
                let found = added.callable.get(&setter)?;
                // Static setters only set properties of subclasses.
                if is_above && !has_own(self) {
                    Some(found.clone())
                } else {
                    added.methods.get(&setter).cloned()
                }
            })?;
            if let Some(closures) = closures {
                let top = self.stack.len();
                self.stack.push(value);
                // Groovy prefers it to a declared setter that fits better.
                let set = match self.choose_closure(&closures, top) {
                    Ok(Some(closure)) => self.run_added(receiver, closure, top).map(|_| true),
                    Ok(None) => self.refuse("converting a value for a setter that metaClass added"),
                    Err(fault) => Err(fault),
                };
                self.stack.truncate(top);
                return set;
            }
        }
        let found = self.find_added(receiver, false, has_own, |added, _| {
            added.properties.get(name).map(drop)
        })?;
        if found.is_none() {
            return Ok(false);
        }
        let Value::Object(handle) = receiver else {
            return self.refuse("setting a property that metaClass added to this value");
        };
        self.state
            .meta
            .values
            .insert((handle, name.to_owned()), value);
        Ok(true)
    }

    /// Whether `metaClass` added something for an object.
    pub(crate) fn has_added(&self, object: Value) -> bool {
        let meta = &self.state.meta;
        let class = object.class(&self.state.heap).unwrap_or(Class::Object);
        matches!(object, Value::Object(handle) if meta.objects.contains_key(&handle))
            || superclasses(class)
                .iter()
                .any(|class| meta.classes.contains_key(class))
    }

    /// Like `has_added`, but not for what was added above its class.
    pub(crate) fn has_own_additions(&self, object: Value) -> bool {
        let meta = &self.state.meta;
        matches!(object, Value::Object(handle) if meta.objects.contains_key(&handle))
            || object
                .class(&self.state.heap)
                .is_some_and(|class| meta.classes.contains_key(&class))
    }

    /// Finds what `get` takes from what was added for the receiver: to the
    /// object itself, to its class, or to a class or interface above it, which
    /// `get` is told.
    fn find_added<T>(
        &self,
        receiver: Value,
        is_static: bool,
        has_own: &dyn Fn(&Self) -> bool,
        get: impl Fn(&Added, bool) -> Option<T>,
    ) -> Result<Option<T>> {
        let meta = &self.state.meta;
        let class = match receiver {
            Value::Class(class) if is_static => class,
            _ => receiver.class(&self.state.heap).unwrap_or(Class::Object),
        };
        let (own, older) = match receiver {
            Value::Object(handle) => (
                meta.objects.get(&handle),
                meta.older
                    .get(&class)
                    .is_some_and(|older| older.contains(&handle)),
            ),
            _ => (None, false),
        };
        if let Some(found) = own.and_then(|added| get(added, false)) {
            return Ok(Some(found));
        }
        let mut found = superclasses(class).into_iter().filter_map(|above| {
            if (older || own.is_some()) && above == class {
                return None;
            }
            let added = meta.classes.get(&above)?;
            Some((above, get(added, above != class)?))
        });
        match found.next() {
            None => Ok(None),
            Some((above, value)) if above == class || !has_own(self) => Ok(Some(value)),
            Some(_) => self.refuse_added_above(),
        }
    }
}

/// The property that a method with this name reads if it takes no arguments.
fn read_by(method: &str) -> Option<String> {
    let name = method.strip_prefix("get");
    property_of(name.or_else(|| method.strip_prefix("is"))?)
}

/// The property of an accessor, from what follows `get`, `is` or `set`.
fn property_of(name: &str) -> Option<String> {
    let property = decapitalized(name);
    (!name.is_empty() && capitalized(&property) == name).then_some(property)
}

/// The function of a closure that was added through `metaClass`.
fn code<'p>(heap: &Heap, program: &'p hir::Program, closure: Value) -> &'p hir::Function {
    match closure.as_closure(heap).map(|closure| &closure.kind) {
        Some(&ClosureKind::Code { index, .. }) => &program.closures[index].function,
        _ => unreachable!("only closures with code are added"),
    }
}

fn target_of<'p>(heap: &Heap, program: &'p hir::Program, variant: Variant) -> Target<'p> {
    let function = code(heap, program, variant.closure);
    (function, &function.overloads[variant.number])
}
