//! Objects of the script's classes: creating them, their fields, methods and
//! properties.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use rustgroovy_ast::Visibility;
use rustgroovy_runtime::{
    Array, Choice, Class, ClassKind, Fault, Instance, Object, Result, Value, capitalized, cast,
    cast_argument, decapitalized, entry_value, has_library_method, has_method, items_of,
    library_overloads, missing_in_class, missing_in_object, other_spelling, read_only_property,
    to_text, type_list, write_only_property,
};
use rustgroovy_sema::hir::{self, Action, OUTER_FIELD};
use rustgroovy_stdlib::{call_method, get_property};

use crate::bytecode::{Member, takes_registers};
use crate::call::{Target, param_classes, signatures, sorted_by};
use crate::names::{is_missing_property, is_not_writable};
use crate::{Interpreter, default_value};

/// A method as the number of its class and its own number there.
pub(crate) type MethodRef = (usize, usize);

/// A chosen constructor or method variant: its number and the parameters that
/// get the arguments.
type Chosen<'f> = (usize, &'f [usize]);

/// The methods with one name that a class has.
#[derive(Debug)]
pub(crate) struct Methods {
    pub(crate) own: Vec<MethodRef>,
    /// Whether objects also have some from a library, if there are any here.
    pub(crate) in_library: bool,
}

/// What a lookup of methods depends on besides the class and the name, which
/// is whether only static ones count and whose code asks, and its result.
pub(crate) type Lookup = ((bool, Option<usize>), Rc<Methods>);

impl<'a> Interpreter<'a> {
    pub(crate) fn code(&self, index: usize) -> &'a hir::ClassCode {
        &self.program.classes[index]
    }

    /// The number of the script class of a value, and whether the value is the
    /// class itself.
    pub(crate) fn own_class(&self, value: Value) -> Option<(usize, bool)> {
        match value {
            Value::Class(class) => Some((class.index()?, true)),
            _ => Some((value.as_instance(&self.state.heap)?.class.index()?, false)),
        }
    }

    /// Runs the static initializers of a class unless they ran. As in Java, only
    /// its static fields and methods and new objects need them, not its name.
    pub(crate) fn initialize(&mut self, index: usize) -> Result<()> {
        if self.state.statics.len() <= index {
            self.state.statics.resize(index + 1, None);
        }
        if self.state.statics[index].is_some() {
            return Ok(());
        }
        let code = self.code(index);
        if let Some(above) = code.class.superclass().and_then(Class::index) {
            self.initialize(above)?;
        }
        let values = code.statics.iter().map(|field| default_value(field.class));
        self.state.statics[index] = Some(values.collect());
        self.run_body(&code.static_initializer, Value::Class(code.class), index)
    }

    pub(crate) fn static_value(&mut self, class: usize, slot: usize) -> Result<Value> {
        self.initialize(class)?;
        let values = self.state.statics[class].as_ref();
        Ok(values.map_or(Value::Null, |values| values[slot]))
    }

    pub(crate) fn set_static(&mut self, class: usize, slot: usize, value: Value) -> Result<()> {
        // The initializers can trigger a collection.
        self.stack.push(value);
        let initialized = self.initialize(class);
        self.stack.pop();
        initialized?;
        if let Some(values) = &mut self.state.statics[class] {
            values[slot] = value;
        }
        Ok(())
    }

    pub(crate) fn field(&self, object: Value, slot: usize) -> Value {
        let object = object.as_instance(&self.state.heap);
        object.map_or(Value::Null, |object| object.fields[slot])
    }

    pub(crate) fn set_field(&mut self, object: Value, slot: usize, value: Value) {
        if let Some(Object::Instance(object)) = self.state.heap.object_mut(object) {
            object.fields[slot] = value;
        }
    }

    /// Runs initializers of a class.
    fn run_body(&mut self, body: &'a hir::Body, this: Value, class: usize) -> Result<()> {
        let code = self.code_of(body)?;
        let run = |interpreter: &mut Self| interpreter.run_code(code);
        self.in_frame(code.registers, Value::Null, this, Some(class), run)?;
        Ok(())
    }

    /// Creates an object. The arguments are on the stack from `start` on.
    pub(crate) fn construct(
        &mut self,
        class: Class,
        start: usize,
        outer: Option<Value>,
        constant: Option<(Value, i32)>,
    ) -> Result<Value> {
        let Some(index) = class.index() else {
            return self.construct_library(class, start);
        };
        self.initialize(index)?;
        let code = self.code(index);
        let captured = code.captures.iter();
        let captured = captured.map(|slot| self.stack[self.base + slot]).collect();
        let mut fields: Vec<_> = code.fields.iter().map(|f| default_value(f.class)).collect();
        if let Some(slot) = code.fields.iter().position(|f| f.name == OUTER_FIELD) {
            fields[slot] = outer.unwrap_or(Value::Null);
        }
        if let Some((name, ordinal)) = constant {
            fields[0] = name;
            fields[1] = Value::Integer(ordinal);
        }
        let object = Instance {
            class,
            fields,
            captured,
        };
        let object = self.state.heap.allocate(Object::Instance(Box::new(object)));
        // Not on the stack, where the arguments end it.
        self.kept.push(object);
        if let Some(chosen) = self.choose_constructor(index, start)? {
            self.run_constructor(object, index, chosen, start)?;
            return Ok(object);
        }
        // Groovy sets the properties from a map after the constructor without
        // parameters.
        let args = self.args(start);
        if let [map] = args[..]
            && map.is(&self.state.heap, Class::Map)
            && let top = self.stack.len()
            && let Some(chosen) = self.choose_constructor(index, top)?
        {
            // Here Groovy does not give null to a single parameter.
            if !chosen.1.is_empty() {
                return Err(Fault::exception(
                    "groovy.lang.GroovyRuntimeException",
                    format!(
                        "Could not find named-arg compatible constructor. Expecting one of:\n{0}(Map)\n{0}()",
                        class.name()
                    ),
                ));
            }
            self.run_constructor(object, index, chosen, top)?;
            let entries = items_of(self, map)?;
            // Setters and conversions can run code of the script.
            self.kept.extend(&entries);
            for entry in entries {
                let Some(Object::Entry(parts)) = self.state.heap.object(entry) else {
                    continue;
                };
                let key = parts.key;
                let value = entry_value(&self.state.heap, entry);
                let name = to_text(self, key)?.to_output();
                self.write_property(object, &name, value)?;
            }
            return Ok(object);
        }
        Err(self.no_constructor(class, start))
    }

    fn no_constructor(&self, class: Class, start: usize) -> Box<Fault> {
        Fault::exception(
            "groovy.lang.GroovyRuntimeException",
            format!(
                "Could not find matching constructor for: {}({})",
                class.name(),
                type_list(self, &self.stack[start..])
            ),
        )
    }

    /// Creates a file, an object of `groovy.json` or an exception of a library.
    fn construct_library(&mut self, class: Class, start: usize) -> Result<Value> {
        if class.is_java() {
            return self.construct_java(class, start);
        }
        let args = self.args(start);
        let made = match class {
            Class::File => rustgroovy_stdlib::new_file(self, &args)?,
            Class::JsonSlurper | Class::JsonBuilder | Class::JsonOptions => {
                rustgroovy_stdlib::new_json(self, class, &args)?
            }
            _ => rustgroovy_stdlib::new_object(self, class, &args)?,
        };
        if let Some(object) = made {
            return Ok(object);
        }
        // These build their message from the arguments.
        let builds_message =
            class.name().starts_with("java.util.") && class.name().contains("Format");
        if !class.is_throwable() || class.is_abstract() || builds_message {
            return self.refuse(&format!("creating objects of {}", class.name()));
        }
        let mut property = None;
        let (message, cause) = match self.stack[start..] {
            // What `@Canonical` and `@Immutable` throw for an unknown name.
            [name, Value::Class(of)]
                if class.name() == "groovy.lang.MissingPropertyException"
                    && let Some(index) = of.index()
                    && name.is(&self.state.heap, Class::String) =>
            {
                let name = to_text(self, name)?.to_output();
                let Fault::Exception { message, .. } = *self.missing_property(index, &name) else {
                    unreachable!("a missing property is an exception")
                };
                let message = message.unwrap_or_default();
                property = self.name_in_message(&message);
                (self.state.heap.string(message), Value::Null)
            }
            _ => self.throwable_args(class, start)?,
        };
        let object = Instance {
            class,
            fields: [message, cause].into_iter().chain(property).collect(),
            captured: Default::default(),
        };
        Ok(self.state.heap.allocate(Object::Instance(Box::new(object))))
    }

    /// The message and cause that a constructor of an exception of a library
    /// gets from the arguments.
    fn throwable_args(&mut self, class: Class, start: usize) -> Result<(Value, Value)> {
        let heap = &self.state.heap;
        let is_throwable = |value: Value| value.class(heap).is_some_and(Class::is_throwable);
        let accepts = |params: &[&str]| {
            let members = class.definition().map(|definition| &definition.members);
            members.is_some_and(|members| members.iter().any(|(_, own)| own == params))
        };
        let is_text = |value: Value| {
            matches!(
                value.class(heap),
                None | Some(Class::String | Class::GStringImpl)
            )
        };
        let parts = match self.stack[start..] {
            [] if accepts(&[]) => None,
            // Groovy cannot choose between the constructors for null.
            [Value::Null] if accepts(&["java.lang.Throwable"]) => {
                return self.refuse(&format!("{} for null", class.name()));
            }
            [message]
                if is_text(message)
                    && (accepts(&["java.lang.String"]) || accepts(&["java.lang.Object"])) =>
            {
                Some((message, Value::Null))
            }
            [Value::Integer(index)] if accepts(&["int"]) && class.name().contains("Index") => {
                let what = match class.simple_name() {
                    "ArrayIndexOutOfBoundsException" => "Array index",
                    "StringIndexOutOfBoundsException" => "String index",
                    _ => "Index",
                };
                let message = format!("{what} out of range: {index}");
                return Ok((self.state.heap.string(message), Value::Null));
            }
            [cause] if is_throwable(cause) && accepts(&["java.lang.Throwable"]) => {
                let text = to_text(self, cause)?;
                return Ok((self.state.heap.string(text), cause));
            }
            [message, cause]
                if is_text(message)
                    && (cause == Value::Null || is_throwable(cause))
                    && accepts(&["java.lang.String", "java.lang.Throwable"]) =>
            {
                Some((message, cause))
            }
            _ => return self.refuse(&format!("this constructor of {}", class.name())),
        };
        Ok(match parts {
            Some((message, cause)) => (cast(self, message, Class::String)?, cause),
            None => (Value::Null, Value::Null),
        })
    }

    /// The constructor for the arguments. A class without constructors has
    /// one without parameters, which is numbered `usize::MAX`.
    fn choose_constructor(&self, index: usize, start: usize) -> Result<Option<Chosen<'a>>> {
        let code = self.code(index);
        if code.constructors.is_empty() {
            // An anonymous class passes its arguments on to its superclass.
            let accepts = code.is_anonymous || self.stack.len() == start;
            return Ok(accepts.then_some((usize::MAX, &[])));
        }
        let functions = code.constructors.iter().map(|c| &c.function);
        self.choose_variant(functions, start, &[])
    }

    /// Chooses among the variants of methods, and those of a library that
    /// take part too, which are numbered after the methods.
    pub(crate) fn choose_variant<'f>(
        &self,
        functions: impl Iterator<Item = &'f hir::Function> + Clone,
        start: usize,
        library: &[Vec<Class>],
    ) -> Result<Option<Chosen<'f>>> {
        let mut all = functions.clone();
        if library.is_empty()
            && let (Some(function), None) = (all.next(), all.next())
            && let Some(used) = self.only_variant(function, start)
        {
            return Ok(Some((0, used)));
        }
        let targets = functions.clone().flat_map(|function| {
            let overloads = function.overloads.iter();
            overloads.map(move |used| (function, &used[..]))
        });
        let Some(mut chosen) = self.choose_target(targets, start, library)? else {
            return Ok(None);
        };
        let mut count = 0;
        for function in functions {
            if let Some(used) = function.overloads.get(chosen) {
                return Ok(Some((count, used)));
            }
            chosen -= function.overloads.len();
            count += 1;
        }
        Ok(Some((count + chosen, &[])))
    }

    /// Chooses among targets and methods of a library, which are numbered after
    /// them.
    pub(crate) fn choose_target<'f>(
        &self,
        targets: impl Iterator<Item = Target<'f>>,
        start: usize,
        library: &[Vec<Class>],
    ) -> Result<Option<usize>> {
        let mut variants: Vec<_> = targets.map(|target| param_classes(&target)).collect();
        for params in library {
            if !variants.contains(params) {
                variants.push(params.clone());
            }
        }
        let params: Vec<&[Class]> = variants.iter().map(|params| &params[..]).collect();
        match self.choose(&params, start)? {
            Choice::Method(chosen) => Ok(Some(chosen)),
            Choice::None => Ok(None),
            Choice::Ambiguous => self.refuse("calls that several methods accept equally well"),
        }
    }

    fn run_constructor(
        &mut self,
        object: Value,
        index: usize,
        (number, used): Chosen<'_>,
        start: usize,
    ) -> Result<()> {
        let code = self.code(index);
        match code.constructors.get(number) {
            Some(constructor) => {
                let function = &constructor.function;
                self.run(function, used, start, Value::Null, object)?;
            }
            None => {
                self.init_super(object, index, start)?;
                self.run_body(&code.initializer, object, index)?;
            }
        }
        Ok(())
    }

    /// Runs a constructor of the superclass with the arguments from `start` on.
    fn init_super(&mut self, object: Value, index: usize, start: usize) -> Result<()> {
        match self.code(index).class.superclass() {
            Some(above) if let Some(above) = above.index() => {
                let Some(chosen) = self.choose_constructor(above, start)? else {
                    return Err(self.no_constructor(self.code(above).class, start));
                };
                self.run_constructor(object, above, chosen, start)
            }
            Some(above) if above.is_throwable() => {
                let (message, cause) = self.throwable_args(above, start)?;
                self.set_field(object, 0, message);
                self.set_field(object, 1, cause);
                Ok(())
            }
            Some(above) if self.stack.len() > start => Err(self.no_constructor(above, start)),
            _ => Ok(()),
        }
    }

    /// `this(args)` or `super(args)` at the start of a constructor.
    pub(crate) fn call_constructor(&mut self, is_super: bool, start: usize) -> Result<()> {
        let (object, Some(index)) = (self.this, self.class) else {
            return self.refuse("calling a constructor here");
        };
        if !is_super {
            let Some(chosen) = self.choose_constructor(index, start)? else {
                return Err(self.no_constructor(self.code(index).class, start));
            };
            return self.run_constructor(object, index, chosen, start);
        }
        self.init_super(object, index, start)?;
        self.run_body(&self.code(index).initializer, object, index)
    }

    /// The methods with this name that the code that runs can call on an
    /// object or class, those of subclasses first.
    pub(crate) fn methods(&self, index: usize, name: &str, only_static: bool) -> Rc<Methods> {
        self.look_up(index, name, only_static, false)
    }

    /// Finds methods and keeps what it found, with `keep_none` also that there
    /// are none.
    pub(crate) fn look_up(
        &self,
        index: usize,
        name: &str,
        only_static: bool,
        keep_none: bool,
    ) -> Rc<Methods> {
        let asked = (only_static, self.class);
        let known = &mut self.methods.borrow_mut()[index];
        if let Some(lookups) = known.get(name)
            && let Some((_, methods)) = lookups.iter().find(|(key, _)| *key == asked)
        {
            return methods.clone();
        }
        let own = self.find_methods(index, name, only_static, false);
        let in_library = !own.is_empty() && has_library_method(self.code(index).class, name);
        let methods = Rc::new(Methods { own, in_library });
        // Scripts can make up any number of names that no method has.
        if keep_none || !methods.own.is_empty() {
            let lookups = known.entry(name.to_owned()).or_default();
            lookups.push((asked, methods.clone()));
        }
        methods
    }

    /// The private methods with this name of the class whose code runs, if the
    /// class is a subclass of it that can have others with the name.
    pub(crate) fn replaced_private(&self, index: usize, name: &str) -> Vec<MethodRef> {
        let Some(sender) = self.class.filter(|&sender| sender != index) else {
            return Vec::new();
        };
        let code = self.code(sender);
        let methods = code.methods.iter().enumerate();
        let private = methods.filter(|(_, method)| {
            method.function.name == name && method.visibility == Visibility::Private
        });
        let found: Vec<_> = private.map(|(number, _)| (sender, number)).collect();
        if found.is_empty() || !self.code(index).class.extends(code.class) {
            return Vec::new();
        }
        found
    }

    /// The code of the methods that `object.&name` can call, and whether the
    /// object is an additional first argument.
    pub(crate) fn pointed_methods(
        &self,
        object: Value,
        name: &str,
    ) -> Vec<(&'a hir::Function, bool)> {
        if object == Value::Script {
            let functions = self.program.functions.iter();
            return functions
                .filter(|function| function.name == name)
                .map(|function| (function, false))
                .collect();
        }
        let Some((index, is_class)) = self.own_class(object) else {
            return Vec::new();
        };
        let private = self.replaced_private(index, name).into_iter();
        let mut methods: Vec<_> = private
            .map(|(class, number)| &self.code(class).methods[number])
            .collect();
        if methods.is_empty() {
            let classes = superclasses(self.code(index).class).into_iter();
            for class in classes.filter_map(Class::index) {
                methods.extend(self.code(class).methods.iter().filter(|method| {
                    method.function.name == name
                        && (method.visibility != Visibility::Private || class == index)
                }));
            }
        }
        methods
            .into_iter()
            .map(|method| (&method.function, is_class && !method.is_static))
            .collect()
    }

    /// The methods that a class declares or inherits, with abstract ones, as its
    /// own code sees them.
    pub(crate) fn declared_methods(&mut self, index: usize, name: &str) -> Vec<MethodRef> {
        let sender = self.class.replace(index);
        let methods = self.find_methods(index, name, false, true);
        self.class = sender;
        methods
    }

    fn find_methods(
        &self,
        index: usize,
        name: &str,
        only_static: bool,
        with_abstract: bool,
    ) -> Vec<MethodRef> {
        let chain = superclasses(self.code(index).class);
        let sender = self.class;
        let sender_in_chain = chain
            .iter()
            .any(|class| class.index().is_some_and(|c| Some(c) == sender));
        let mut found: Vec<MethodRef> = Vec::new();
        for class in chain {
            let Some(other) = class.index() else {
                continue;
            };
            // A class can also declare the method of a property with another return
            // type. Groovy prefers the one of the property.
            let methods = self.code(other).methods.iter().enumerate();
            let (getters, others): (Vec<_>, Vec<_>) = methods.partition(|(_, m)| is_getter(m));
            for (number, method) in getters.into_iter().chain(others) {
                // Private methods are those of the sender if it is in the chain.
                let private_ok = if sender_in_chain {
                    sender == Some(other)
                } else {
                    other == index
                };
                if method.function.name != name
                    || (method.action == Action::Abstract && !with_abstract)
                    || (only_static && !method.is_static)
                    || (method.visibility == Visibility::Private && !private_ok)
                    || (class.is_interface() && method.is_static && other != index)
                {
                    continue;
                }
                let replaced = found.iter().any(|&(c, m)| {
                    same_params(&self.code(c).methods[m].function, &method.function)
                });
                if !replaced {
                    found.push((other, number));
                }
            }
        }
        found
    }

    /// Calls a method of an object or class of the script. Returns `None` if
    /// it has none for these arguments.
    pub(crate) fn call_member(
        &mut self,
        receiver: Value,
        name: &str,
        start: usize,
    ) -> Result<Option<Value>> {
        let Some((index, is_class)) = self.own_class(receiver) else {
            return Ok(None);
        };
        if let Some(value) = self.call_category(receiver, name, start)? {
            return Ok(Some(value));
        }
        let has_own = |this: &Self| !this.methods(index, name, is_class).own.is_empty();
        if let Some(value) = self.call_added(receiver, name, start, &has_own)? {
            return Ok(Some(value));
        }
        let methods = self.methods(index, name, is_class);
        let candidates = &methods.own;
        let library = is_class || methods.in_library;
        if let Some(value) =
            self.call_candidates(receiver, candidates, library, name, start, false)?
        {
            return Ok(Some(value));
        }
        // Groovy only tries again without the casts for objects.
        if !is_class
            && self.drop_casts(start)
            && let Some(value) =
                self.call_candidates(receiver, candidates, library, name, start, false)?
        {
            return Ok(Some(value));
        }
        if let Some(value) = self.call_category_unpacked(receiver, name, start)? {
            return Ok(Some(value));
        }
        if let Some(value) = self.call_added_unpacked(receiver, name, start)? {
            return Ok(Some(value));
        }
        let args = self.args(start);
        if !is_class
            && let [list] = args[..]
            && list.is(&self.state.heap, Class::List)
            && !candidates.is_empty()
        {
            // The items of a single list can be the arguments.
            let items = items_of(self, list)?;
            let found = self.with_args(&items, |this, start| {
                this.call_candidates(receiver, candidates, library, name, start, true)
            })?;
            if found.is_some() {
                return Ok(found);
            }
        }
        // A static method that `metaClass` added to a superclass, and that the
        // own methods hid until now.
        if !is_class
            && !candidates.is_empty()
            && let Some(value) = self.call_added(receiver, name, start, &|_| false)?
        {
            return Ok(Some(value));
        }
        if is_class && let Some(value) = self.call_on_enum(index, name, start)? {
            return Ok(Some(value));
        }
        if !is_class
            && let ("getProperty", [property]) = (name, &args[..])
            && property.is_text(&self.state.heap)
            && !is_record(self.code(index).class)
        {
            let property = to_text(self, *property)?.to_output();
            return self.read_property(receiver, &property).map(Some);
        }
        if has_method(&self.state.heap, receiver, name, &args) {
            return self.call_library(receiver, name, start).map(Some);
        }
        if self.has_member_property(index, name, is_class) {
            let value = self.read_property(receiver, name)?;
            if value.is(&self.state.heap, Class::Closure) {
                self.kept.push(value);
                self.drop_casts(start);
                return self.try_closure(value, start);
            }
        }
        if !is_class {
            let array = self.args_array(start);
            for hook in ["methodMissing", "invokeMethod"] {
                if let Some(value) = self.call_hook(receiver, index, hook, name, Some(array))? {
                    return Ok(Some(value));
                }
            }
        }
        match self.outer(receiver, index) {
            Some(outer) => self.with_args(&args, |this, to| {
                this.copy_casts(start, to);
                this.try_call(outer, name, to, false)
            }),
            None => Ok(None),
        }
    }

    /// Calls a method that Groovy calls on its own, such as `methodMissing`,
    /// with the name of a member and maybe a value. Returns `None` if the
    /// object has no such method.
    fn call_hook(
        &mut self,
        receiver: Value,
        index: usize,
        hook: &str,
        name: &str,
        value: Option<Value>,
    ) -> Result<Option<Value>> {
        let found = self
            .methods(index, hook, false)
            .own
            .iter()
            .find_map(|&(class, number)| {
                let function = &self.code(class).methods[number].function;
                Some((class, number, hook_variant(function, value.is_some())?))
            });
        let Some((class, number, used)) = found else {
            return Ok(None);
        };
        let top = self.push_hook_args(name, value);
        let result = self.run_method(receiver, class, number, used, top);
        self.stack.truncate(top);
        result.map(Some)
    }

    /// Whether a class or a class or interface above it declares this method of
    /// `GroovyObject`, which records are not. This is cheaper than finding it.
    pub(crate) fn declares(&self, class: Class, name: &str) -> bool {
        if is_record(class) {
            return false;
        }
        let methods = class.index().map(|index| &self.code(index).methods);
        methods.is_some_and(|methods| methods.iter().any(|method| method.function.name == name))
            || class
                .superclass()
                .is_some_and(|above| self.declares(above, name))
            || class
                .interfaces()
                .iter()
                .any(|&above| self.declares(above, name))
    }

    /// The arguments from `start` on as an `Object[]`.
    pub(crate) fn args_array(&mut self, start: usize) -> Value {
        let items = self.args(start);
        let array = Array {
            class: Class::ObjectArray,
            items,
        };
        self.state.heap.allocate(Object::Array(array))
    }

    /// Pushes the name and value for a hook. Returns where they start.
    pub(crate) fn push_hook_args(&mut self, name: &str, value: Option<Value>) -> usize {
        let top = self.stack.len();
        let name = self.state.heap.string(name);
        self.stack.push(name);
        self.stack.extend(value);
        top
    }

    /// The methods in the order in which Groovy compares them, which only
    /// matters for null. Those of superclasses are first.
    pub(crate) fn in_order<'m>(
        &self,
        candidates: &'m [MethodRef],
        start: usize,
    ) -> Cow<'m, [MethodRef]> {
        if candidates.len() < 2 || !self.stack[start..].contains(&Value::Null) {
            return Cow::Borrowed(candidates);
        }
        let mut sorted = candidates.to_vec();
        sorted.sort_by_cached_key(|&(class, method)| {
            let function = &self.program.classes[class].methods[method].function;
            let level = candidates.iter().position(|&(other, _)| other == class);
            let used = function.overloads.last().map_or(&[][..], |used| used);
            (std::cmp::Reverse(level), sorted_by(&(function, used)))
        });
        Cow::Owned(sorted)
    }

    /// Calls the best of these methods and those of Groovy for the arguments,
    /// or returns `None` if none of them fits. The arguments are `unpacked` if
    /// they are the items of a list. `library` is false if Groovy is known to
    /// have no method with this name.
    pub(crate) fn call_candidates(
        &mut self,
        receiver: Value,
        candidates: &[MethodRef],
        library: bool,
        name: &str,
        start: usize,
        unpacked: bool,
    ) -> Result<Option<Value>> {
        if candidates.is_empty() {
            return Ok(None);
        }
        let program = self.program;
        let candidates = &self.in_order(candidates, start)[..];
        let functions = candidates
            .iter()
            .map(|&(c, m)| &program.classes[c].methods[m].function);
        let heap = &self.state.heap;
        let args = &self.stack[start..];
        let library = if library {
            receiver
                .class(heap)
                .and_then(|class| library_overloads(class, heap, name, args))
        } else {
            Some(Vec::new())
        };
        let library = match library {
            Some(library) => library,
            None if has_method(heap, receiver, name, args) => {
                return self.refuse("a method that Groovy also has with other parameter types");
            }
            None => Vec::new(),
        };
        let Some((number, used)) = self.choose_variant(functions, start, &library)? else {
            return Ok(None);
        };
        let Some(&(class, method)) = candidates.get(number) else {
            return self.call_library(receiver, name, start).map(Some);
        };
        if unpacked {
            self.check_unpacked(
                &program.classes[class].methods[method].function,
                used,
                start,
            )?;
        }
        self.run_method(receiver, class, method, used, start)
            .map(Some)
    }

    /// Calls a method that Groovy has for every object or class.
    pub(crate) fn call_library(
        &mut self,
        receiver: Value,
        name: &str,
        start: usize,
    ) -> Result<Value> {
        if let Some(value) = self.print_call(name, start)? {
            return Ok(value);
        }
        if name == "use" {
            return self.use_categories(start);
        }
        let args = self.args(start);
        call_method(self, receiver, name, &args)
    }

    pub(crate) fn run_method(
        &mut self,
        receiver: Value,
        class: usize,
        number: usize,
        used: &[usize],
        start: usize,
    ) -> Result<Value> {
        let method = &self.code(class).methods[number];
        if method.is_static {
            self.initialize(class)?;
        }
        let this = if method.is_static {
            Value::Class(self.code(class).class)
        } else {
            receiver
        };
        match method.action {
            Action::Run => self.run(&method.function, used, start, Value::Null, this),
            Action::Abstract => unreachable!("abstract methods are not called"),
            Action::Get(slot) if method.is_static => self.static_value(class, slot),
            Action::Get(slot) => Ok(self.field(this, slot)),
            Action::Set(slot) => {
                let value = self.stack.get(start).copied().unwrap_or(Value::Null);
                let value = cast_argument(self, value, method.function.params[0].class)?;
                if method.is_static {
                    self.set_static(class, slot, value)?
                } else {
                    self.set_field(this, slot, value)
                }
                Ok(Value::Null)
            }
        }
    }

    /// `values()` and `valueOf(name)` of an enum.
    fn call_on_enum(&mut self, index: usize, name: &str, start: usize) -> Result<Option<Value>> {
        let code = self.code(index);
        if !is_enum(code.class) {
            return Ok(None);
        }
        Ok(Some(match (name, &self.stack[start..]) {
            ("values", []) => {
                let items = (0..code.constants).map(|slot| self.static_value(index, slot));
                let items = items.collect::<Result<Vec<_>>>()?;
                let class = code.class.array_of().unwrap_or(Class::ObjectArray);
                let array = Array { class, items };
                self.state.heap.allocate(Object::Array(array))
            }
            ("valueOf", &[text]) if text.is_text(&self.state.heap) => {
                let text = to_text(self, text)?.to_output();
                let mut constants = 0..code.constants;
                match constants.find(|&slot| code.statics[slot].name == text) {
                    Some(slot) => self.static_value(index, slot)?,
                    None => {
                        let class = code.class.name();
                        let message = format!("No enum constant {class}.{text}");
                        return Err(Fault::illegal_argument(message));
                    }
                }
            }
            _ => return Ok(None),
        }))
    }

    /// `super.name(args)`
    pub(crate) fn call_super(&mut self, name: &str, start: usize) -> Result<Value> {
        let receiver = self.this;
        let above = self
            .class
            .and_then(|index| self.code(index).class.superclass());
        if let Some(above) = above.and_then(Class::index) {
            let only_static = matches!(receiver, Value::Class(_));
            let methods = self.methods(above, name, only_static);
            let mut candidates = &methods.own;
            // Unlike other calls, this one prefers what the class declares to the
            // getter of a property.
            let declared = self.declared_instead(candidates);
            if let Some(declared) = &declared
                && self.stack.len() == start
            {
                candidates = declared;
            }
            if let Some(value) =
                self.call_candidates(receiver, candidates, true, name, start, false)?
            {
                return Ok(value);
            }
        }
        self.call_library(receiver, name, start)
    }

    /// The method without parameters that a class declares next to the getter of a
    /// property with the same name.
    fn declared_instead(&self, candidates: &[MethodRef]) -> Option<Vec<MethodRef>> {
        let methods = |class| &self.code(class).methods;
        let &(class, getter) = candidates
            .iter()
            .find(|&&(class, number)| is_getter(&methods(class)[number]))?;
        let name = &methods(class)[getter].function.name;
        let number = methods(class).iter().position(|method| {
            method.action == Action::Run
                && method.function.name == *name
                && method.function.overloads.iter().any(Vec::is_empty)
        })?;
        Some(vec![(class, number)])
    }

    /// The class of `this` if all its methods with this name are static. Groovy
    /// calls those without the object if there is no receiver.
    pub(crate) fn static_only(&self, name: &str) -> Option<Value> {
        let (index, _) = self.own_class(self.this)?;
        let own = &self.methods(index, name, false).own;
        let mut own = own.iter().map(|&(c, m)| &self.code(c).methods[m]);
        let class = Value::Class(self.code(index).class);
        (own.len() > 0 && own.all(|method| method.is_static)).then_some(class)
    }

    /// The object or class that one of an inner class falls back on.
    fn outer(&self, receiver: Value, index: usize) -> Option<Value> {
        let code = self.code(index);
        if !matches!(receiver, Value::Class(_))
            && let Some(slot) = code.fields.iter().position(|f| f.name == OUTER_FIELD)
        {
            return Some(self.field(receiver, slot));
        }
        code.outer.map(|outer| Value::Class(self.code(outer).class))
    }

    /// The closest object around `this`, itself included, of a class.
    pub(crate) fn outer_object(&self, class: Class) -> Result<Value> {
        let mut object = self.this;
        loop {
            let heap = &self.state.heap;
            if object.class(heap).is_some_and(|own| own.extends(class)) {
                return Ok(object);
            }
            match self.own_class(object) {
                Some((index, false)) if let Some(outer) = self.outer(object, index) => {
                    object = outer;
                }
                _ => return self.refuse("this object around another one"),
            }
        }
    }

    /// The fault for a method that an object or class of the script lacks.
    pub(crate) fn missing_member(
        &mut self,
        receiver: Value,
        name: &str,
        start: usize,
    ) -> Box<Fault> {
        match self.own_class(receiver) {
            Some((index, is_class)) => self.missing_in_own(index, is_class, name, start),
            None => Fault::unsupported("calling methods of this value"),
        }
    }

    pub(crate) fn missing_in_own(
        &mut self,
        index: usize,
        is_static: bool,
        name: &str,
        start: usize,
    ) -> Box<Fault> {
        let program = self.program;
        let class = program.classes[index].class;
        let mut own = Vec::new();
        let classes = superclasses(class)
            .into_iter()
            .filter(|class| !class.is_interface());
        for other in classes.filter_map(Class::index) {
            for method in &program.classes[other].methods {
                if method.visibility != Visibility::Private || other == index {
                    own.extend(signatures(&method.function));
                }
            }
        }
        own.sort_by_key(|method| method.name);
        let args = self.args(start);
        missing_in_class(self, class, is_static, &own, name, &args)
    }

    /// The field with this name that the code that runs can see: the number
    /// of the class whose statics hold it, its slot, and whether it is static.
    pub(crate) fn visible_field(
        &self,
        index: usize,
        name: &str,
        only_static: bool,
    ) -> Option<(usize, usize, bool)> {
        let sender = self.class;
        let visible = |field: &hir::Field| {
            field.name == name
                && (field.visibility != Visibility::Private
                    || field.owner == Some(index)
                    || (sender.is_some() && field.owner == sender))
        };
        let code = self.code(index);
        if !only_static {
            // The code of a superclass sees its own field first.
            let fields = &code.fields;
            let own = sender.and_then(|sender| {
                let own = |f: &hir::Field| f.name == name && f.owner == Some(sender);
                fields.iter().position(own)
            });
            if let Some(slot) = own.or_else(|| fields.iter().rposition(visible)) {
                return Some((index, slot, false));
            }
        }
        for class in superclasses(code.class)
            .iter()
            .filter_map(|class| class.index())
        {
            if let Some(slot) = self.code(class).statics.iter().position(visible) {
                return Some((class, slot, true));
            }
        }
        None
    }

    fn getter(&self, index: usize, name: &str, only_static: bool) -> Option<MethodRef> {
        let name = capitalized(name);
        let get = self.methods(index, &format!("get{name}"), only_static);
        // Most properties have no `isName()`, and there are only so many getters.
        let is = self.look_up(
            index,
            &format!("is{name}"),
            only_static,
            !get.own.is_empty(),
        );
        self.choose_getter(&get.own, &is.own)
    }

    /// The private getter of the class whose code runs, before that of the
    /// class, which is a subclass of it.
    pub(crate) fn private_getter(&self, index: usize, name: &str) -> Option<MethodRef> {
        if self.class.is_none_or(|sender| sender == index)
            || self.declares(self.code(index).class, "getProperty")
        {
            return None;
        }
        let name = capitalized(name);
        let get = self.replaced_private(index, &format!("get{name}"));
        let is = self.replaced_private(index, &format!("is{name}"));
        self.choose_getter(&get, &is)
    }

    fn choose_getter(&self, get: &[MethodRef], is: &[MethodRef]) -> Option<MethodRef> {
        let no_params = |&(c, m): &MethodRef| {
            let function = &self.code(c).methods[m].function;
            function.overloads.iter().any(Vec::is_empty)
        };
        let is = is.iter().copied().filter(no_params).find(|&(c, m)| {
            let returns = self.code(c).methods[m].function.returns;
            returns == hir::Returns::Value(Class::PrimitiveBoolean)
        });
        is.or_else(|| get.iter().copied().find(no_params))
    }

    /// What reading a property of an object does, in the order of
    /// `read_member`.
    #[inline(never)]
    pub(crate) fn readable(&self, index: usize, name: &str) -> Member<'a> {
        let own = self.code(index).class;
        if name == "metaClass" || self.declares(own, "getProperty") {
            return Member::Other;
        }
        let getter = self.private_getter(index, name);
        if let Some((class, number)) = getter.or_else(|| self.getter(index, name, false)) {
            let class = self.code(class);
            let method = &class.methods[number];
            return match method.action {
                _ if method.is_static => Member::Other,
                Action::Get(slot) => Member::Field(slot, Class::Object),
                Action::Run
                    if class.captures.is_empty() && takes_registers(&method.function, 0, 0) =>
                {
                    Member::Getter(&method.function)
                }
                _ => Member::Other,
            };
        }
        match self.visible_field(index, name, false) {
            Some((_, slot, false)) => Member::Field(slot, Class::Object),
            _ => Member::Other,
        }
    }

    /// What writing a property of an object does, in the order of
    /// `write_member`.
    #[inline(never)]
    pub(crate) fn writable(&self, index: usize, name: &str) -> Member<'a> {
        let own = self.code(index);
        if name == "metaClass"
            || self.declares(own.class, "setProperty")
            || self.is_only_read(index, name, false)
        {
            return Member::Other;
        }
        let setters = self.methods(index, &format!("set{}", capitalized(name)), false);
        match setters.own[..] {
            [] => match self.visible_field(index, name, false) {
                Some((_, slot, false)) if !own.fields[slot].is_final => {
                    Member::Field(slot, own.fields[slot].class)
                }
                _ => Member::Other,
            },
            [(class, number)] if !setters.in_library => {
                let method = &self.code(class).methods[number];
                match (method.action, &method.function.params[..]) {
                    (Action::Set(slot), [param]) if !method.is_static => {
                        Member::Field(slot, param.class)
                    }
                    _ => Member::Other,
                }
            }
            _ => Member::Other,
        }
    }

    /// Whether a name with a capital letter finds a property only when it is
    /// read, because `setName` belongs to `name`.
    fn is_only_read(&self, index: usize, name: &str, only_static: bool) -> bool {
        other_spelling(name).is_some() && self.visible_field(index, name, only_static).is_none()
    }

    fn has_member_property(&self, index: usize, name: &str, only_static: bool) -> bool {
        self.getter(index, name, only_static).is_some()
            || self.visible_field(index, name, only_static).is_some()
    }

    /// Whether a class finds a static property in the class `above`.
    pub(crate) fn declares_static(&self, index: usize, above: usize, name: &str) -> bool {
        let getter = self.getter(index, name, true);
        let field = self.visible_field(index, name, true);
        getter.is_some_and(|(class, _)| class == above)
            || field.is_some_and(|(class, ..)| class == above)
    }

    /// Reads a property of an object or class of the script. Returns `None`
    /// for other values.
    pub(crate) fn read_member(&mut self, receiver: Value, name: &str) -> Result<Option<Value>> {
        let Some((index, is_class)) = self.own_class(receiver) else {
            return Ok(None);
        };
        if !is_class
            && self.declares(self.code(index).class, "getProperty")
            && let Some(value) = self.call_hook(receiver, index, "getProperty", name, None)?
        {
            return Ok(Some(value));
        }
        let has_own = |this: &Self, name: &str| this.has_member_property(index, name, is_class);
        if let Some(value) = self.read_added(receiver, name, &has_own)? {
            return Ok(Some(value));
        }
        if let Some((class, method)) = self.getter(index, name, is_class) {
            let top = self.stack.len();
            return self.run_method(receiver, class, method, &[], top).map(Some);
        }
        if let Some((class, slot, is_static)) = self.visible_field(index, name, is_class) {
            return Ok(Some(if is_static {
                self.static_value(class, slot)?
            } else {
                self.field(receiver, slot)
            }));
        }
        let code = self.code(index);
        if let Some(other) = other_spelling(name)
            && (self.has_member_property(index, &other, is_class)
                || rustgroovy_runtime::has_property(
                    if is_class {
                        Class::Class
                    } else {
                        code.class.library_class()
                    },
                    &other,
                ))
        {
            return self.read_member(receiver, &other);
        }
        match name {
            "MIN_VALUE" | "MAX_VALUE" if is_class && is_enum(code.class) && code.constants > 0 => {
                let slot = if name == "MIN_VALUE" {
                    0
                } else {
                    code.constants - 1
                };
                return self.static_value(index, slot).map(Some);
            }
            _ if is_class && rustgroovy_runtime::has_property(Class::Class, name) => {
                return get_property(self, receiver, name).map(Some);
            }
            "class" => return Ok(Some(Value::Class(code.class))),
            _ if !is_class
                && rustgroovy_runtime::has_property(code.class.library_class(), name) =>
            {
                let getter = format!("get{}", capitalized(name));
                return call_method(self, receiver, &getter, &[]).map(Some);
            }
            _ => {}
        }
        let write_only = self.write_only(receiver, index, name, is_class)?;
        if !is_class {
            for hook in ["get", "propertyMissing"] {
                if let Some(value) = self.call_hook(receiver, index, hook, name, None)? {
                    return Ok(Some(value));
                }
            }
        }
        // Only the code of a class finds the object around it in spite of a setter.
        let class = self.code(index).class;
        let is_inside = superclasses(class)
            .iter()
            .any(|class| class.index().is_some() && class.index() == self.class);
        if !is_inside && let Some(fault) = write_only {
            return Err(fault);
        }
        if let Some(outer) = self.outer(receiver, index) {
            match self.read_property(outer, name) {
                Err(fault) if is_missing_property(&fault) => {}
                result => return result.map(Some),
            }
        }
        Err(write_only.unwrap_or_else(|| self.missing_property(index, name)))
    }

    /// The exception for reading a property without a getter or field, if it
    /// has a setter.
    fn write_only(
        &self,
        receiver: Value,
        index: usize,
        name: &str,
        is_class: bool,
    ) -> Result<Option<Box<Fault>>> {
        let setter = format!("set{}", capitalized(name));
        let is_readable = is_class && self.has_member_property(index, name, false);
        if is_readable || decapitalized(&setter["set".len()..]) != name {
            return Ok(None);
        }
        let setters = self.methods(index, &setter, false);
        let overloads = setters.own.iter().flat_map(|&(class, method)| {
            let function = &self.code(class).methods[method].function;
            function.overloads.iter()
        });
        match overloads.filter(|params| params.len() == 1).count() {
            0 if !self.has_added_setter(receiver, name)? => return Ok(None),
            0 | 1 => {}
            _ if is_class => return Ok(None),
            // Groovy throws different exceptions, depending on how it is read.
            _ => return self.refuse("reading a property that only has several setters"),
        }
        Ok(Some(write_only_property(self.code(index).class, name)))
    }

    fn missing_property(&self, index: usize, name: &str) -> Box<Fault> {
        let class = self.code(index).class;
        let mut own: Vec<String> = Vec::new();
        for other in superclasses(class).iter().filter_map(|class| class.index()) {
            let code = self.code(other);
            let fields = code.fields.iter().chain(&code.statics);
            let fields = fields.filter(|f| f.owner == Some(other) && f.name != OUTER_FIELD);
            let getters = code.methods.iter().filter_map(|method| {
                let function = &method.function;
                let name = function
                    .name
                    .strip_prefix("get")
                    .or_else(|| function.name.strip_prefix("is"))?;
                let no_params = function.overloads.iter().any(Vec::is_empty);
                (no_params && !name.is_empty()).then(|| decapitalized(name))
            });
            for name in fields.map(|f| f.name.clone()).chain(getters) {
                if !own.contains(&name) {
                    own.push(name);
                }
            }
        }
        let own: Vec<&str> = own.iter().map(String::as_str).collect();
        missing_in_object(class, &own, name)
    }

    /// Writes a property of an object or class of the script. Returns `false`
    /// for other values.
    pub(crate) fn write_member(
        &mut self,
        receiver: Value,
        name: &str,
        value: Value,
    ) -> Result<bool> {
        let Some((index, is_class)) = self.own_class(receiver) else {
            return Ok(false);
        };
        if !is_class
            && self.declares(self.code(index).class, "setProperty")
            && self
                .call_hook(receiver, index, "setProperty", name, Some(value))?
                .is_some()
        {
            return Ok(true);
        }
        let has_own = |this: &Self| this.has_member_property(index, name, is_class);
        if self.write_added(receiver, name, value, &has_own)? {
            return Ok(true);
        }
        self.write_declared(receiver, index, is_class, name, value)
    }

    /// Like `write_member`, but without what `metaClass` added.
    pub(crate) fn write_declared(
        &mut self,
        receiver: Value,
        index: usize,
        is_class: bool,
        name: &str,
        value: Value,
    ) -> Result<bool> {
        if self.is_only_read(index, name, is_class) {
            return self.write_missing(receiver, index, is_class, name, value);
        }
        let setter = format!("set{}", capitalized(name));
        let setters = self.methods(index, &setter, is_class);
        let program = self.program;
        let mut params = setters.own.iter().flat_map(|&(class, method)| {
            let function = &program.classes[class].methods[method].function;
            let single = function.overloads.iter().filter(|used| used.len() == 1);
            single.map(|used| function.params[used[0]].class)
        });
        let (first, second) = (params.next(), params.next());
        // An added getter hides several setters, but not a single one.
        if second.is_some() && self.has_added_getter(receiver, name)? {
            return Err(read_only_property(self.code(index).class, name));
        }
        // Groovy only converts the value if there is no other setter.
        let value = match (first, second) {
            (Some(class), None) => cast(self, value, class)?,
            _ => value,
        };
        let top = self.stack.len();
        self.stack.push(value);
        let set = self.call_candidates(receiver, &setters.own, true, name, top, false)?;
        if set.is_none() && second.is_some() {
            return Err(self.missing_member(receiver, &setter, top));
        }
        self.stack.truncate(top);
        if set.is_some() {
            return Ok(true);
        }
        let field = self.visible_field(index, name, is_class);
        if let Some((class, slot, is_static)) = field {
            let declared = if is_static {
                &self.code(class).statics[slot]
            } else {
                &self.code(index).fields[slot]
            };
            if !declared.is_final {
                let value = cast(self, value, declared.class)?;
                if is_static {
                    self.set_static(class, slot, value)?
                } else {
                    self.set_field(receiver, slot, value)
                }
                return Ok(true);
            }
        }
        if field.is_some()
            || self.getter(index, name, is_class).is_some()
            || self.has_added_getter(receiver, name)?
        {
            return Err(read_only_property(self.code(index).class, name));
        }
        self.write_missing(receiver, index, is_class, name, value)
    }

    /// Writes a property that the class does not have itself.
    fn write_missing(
        &mut self,
        receiver: Value,
        index: usize,
        is_class: bool,
        name: &str,
        value: Value,
    ) -> Result<bool> {
        if !is_class {
            for hook in ["set", "propertyMissing"] {
                if self
                    .call_hook(receiver, index, hook, name, Some(value))?
                    .is_some()
                {
                    return Ok(true);
                }
            }
        }
        if let Some(outer) = self.outer(receiver, index) {
            match self.write_property(outer, name, value) {
                Err(fault) if is_not_writable(&fault) => {}
                result => return result.map(|()| true),
            }
        }
        // Reached with a setter that `metaClass.static` added.
        if self.has_added_setter(receiver, name)? {
            return Err(write_only_property(self.code(index).class, name));
        }
        Err(self.missing_property(index, name))
    }

    /// `object.@name`
    pub(crate) fn attribute(&mut self, object: Value, name: &str) -> Result<Value> {
        if let Some(class) = self.java_class(object) {
            return self.java_attribute(object, class, name, None);
        }
        let Some((index, is_class)) = self.own_class(object) else {
            return self.refuse("`.@` on this value");
        };
        match self.visible_field(index, name, is_class) {
            Some((class, slot, true)) => self.static_value(class, slot),
            Some((_, slot, false)) => Ok(self.field(object, slot)),
            None => Err(self.missing_field(index, name)),
        }
    }

    /// The properties of an object of a script class in the order of
    /// `getProperties()`: public fields of superclasses, the own fields, and
    /// then the other getters by name.
    pub(crate) fn list_properties(&mut self, object: Value) -> Result<Vec<(String, Value)>> {
        let Some((index, false)) = self.own_class(object) else {
            return self.refuse("the properties of this value");
        };
        let code = self.code(index);
        let above = superclasses(code.class);
        let in_library = code.class.library_class() != Class::Object;
        if in_library || above.iter().any(|class| class.is_java()) {
            return self.refuse("the properties of an object that extends a class of a library");
        }
        if self.has_added(object) {
            return self.refuse("the properties of an object with members that metaClass added");
        }
        let mut getters: BTreeMap<String, &str> = BTreeMap::new();
        // Who declares a name: the class and whether that is usual, which
        // static members and getters that are not public are not.
        let mut declared: HashMap<String, HashSet<(usize, bool)>> = HashMap::new();
        let mut declare = |name: &str, class: usize, is_usual: bool| {
            let known = declared.entry(name.to_owned()).or_default();
            known.insert((class, is_usual));
        };
        for class in above.iter().filter_map(|class| class.index()) {
            let code = self.code(class);
            for field in code.fields.iter().filter(|f| f.owner == Some(class)) {
                declare(&field.name, class, true);
            }
            for field in &code.statics {
                declare(&field.name, class, false);
            }
            for method in &code.methods {
                let function = &method.function;
                let is_boolean = function.returns == hir::Returns::Value(Class::PrimitiveBoolean);
                let is = function.name.strip_prefix("is").filter(|_| is_boolean);
                let name = is.or_else(|| function.name.strip_prefix("get"));
                let Some(name) = name.filter(|name| !name.is_empty()).map(decapitalized) else {
                    continue;
                };
                if function.returns == hir::Returns::Void
                    || !function.overloads.iter().any(Vec::is_empty)
                {
                    continue;
                }
                let is_usual = !method.is_static && method.visibility == Visibility::Public;
                declare(&name, class, is_usual);
                if is_usual {
                    let getter = getters.entry(name).or_default();
                    // Groovy prefers `isName()`.
                    if is.is_some() || getter.is_empty() {
                        *getter = &function.name;
                    }
                }
            }
        }
        let mut names = declared.values();
        if names.any(|by| by.len() > 1 && by.iter().any(|(_, is_usual)| !is_usual)) {
            return self.refuse(
                "the properties of an object if a static member or a getter that is not public \
                 shares its name",
            );
        }
        getters.remove("metaClass");
        // Each one with its getter, or else with its field.
        let mut found: Vec<(&str, std::result::Result<&str, usize>)> = Vec::new();
        for (slot, field) in code.fields.iter().enumerate() {
            let is_public = field.visibility == Visibility::Public;
            if field.is_from_trait {
                if is_public {
                    return self.refuse("the properties of an object with a public trait field");
                }
                continue;
            }
            let getter = getters.get(&field.name).copied();
            let is_own = field.owner == Some(index);
            let is_visible = is_own || field.visibility != Visibility::Private;
            let is_listed = is_public || getter.is_some() || (is_own && is_record(code.class));
            if !is_visible || !is_listed {
                // It hides a public field of a class above.
                found.retain(|(name, _)| *name != field.name);
                continue;
            }
            let source = getter.ok_or(slot);
            match found.iter_mut().find(|(name, _)| *name == field.name) {
                Some((_, known)) => *known = source,
                None => found.push((&field.name, source)),
            }
        }
        for (name, getter) in &getters {
            if !found.iter().any(|(known, _)| known == name) {
                found.push((name, Ok(getter)));
            }
        }
        let mut properties = Vec::new();
        for (name, source) in found {
            let value = match source {
                Ok(getter) => self.call_value(object, getter, self.stack.len())?,
                Err(slot) => self.field(object, slot),
            };
            self.kept.push(value);
            properties.push((name.to_owned(), value));
        }
        Ok(properties)
    }

    /// The exception for a field that a script class does not declare itself.
    fn missing_field(&self, index: usize, name: &str) -> Box<Fault> {
        if name == "metaClass" {
            return Fault::unsupported("`.@metaClass`");
        }
        let class = self.code(index).class.name();
        let message = format!("No such field: {name} for class: {class}");
        Fault::exception("groovy.lang.MissingFieldException", message)
    }

    /// `object.@name = value`
    pub(crate) fn set_attribute(&mut self, object: Value, name: &str, value: Value) -> Result<()> {
        if let Some(class) = self.java_class(object) {
            let set = self.java_attribute(object, class, name, Some(value));
            return set.map(drop);
        }
        let Some((index, is_class)) = self.own_class(object) else {
            return self.refuse("`.@` on this value");
        };
        let Some((class, slot, is_static)) = self.visible_field(index, name, is_class) else {
            return Err(self.missing_field(index, name));
        };
        let declared = if is_static {
            &self.code(class).statics[slot]
        } else {
            &self.code(index).fields[slot]
        };
        let value = cast(self, value, declared.class)?;
        if is_static {
            self.set_static(class, slot, value)?
        } else {
            self.set_field(object, slot, value)
        }
        Ok(())
    }

    /// `super.name`
    pub(crate) fn super_property(&mut self, name: &str) -> Result<Value> {
        let receiver = self.this;
        let above = self
            .class
            .and_then(|index| self.code(index).class.superclass()?.index());
        if let Some(above) = above {
            let only_static = matches!(receiver, Value::Class(_));
            if let Some((class, method)) = self.getter(above, name, only_static) {
                let top = self.stack.len();
                return self.run_method(receiver, class, method, &[], top);
            }
        }
        self.read_property(receiver, name)
    }
}

/// The parameters of a method that Groovy calls with the name of a member,
/// and with a value if `has_value`, if it can be called so.
pub(crate) fn hook_variant(function: &hir::Function, has_value: bool) -> Option<&Vec<usize>> {
    let params: &[Class] = if has_value {
        &[Class::String, Class::Object]
    } else {
        &[Class::String]
    };
    function.overloads.iter().find(|used| {
        let classes = used.iter().map(|&param| function.params[param].class);
        classes.eq(params.iter().copied())
    })
}

fn is_enum(class: Class) -> bool {
    class.definition().map(|definition| definition.kind) == Some(ClassKind::Enum)
}

/// A class and all classes and interfaces above it, closest first.
pub(crate) fn superclasses(class: Class) -> Vec<Class> {
    fn add(class: Class, out: &mut Vec<Class>) {
        if out.contains(&class) {
            return;
        }
        out.push(class);
        if let Some(above) = class.superclass() {
            add(above, out);
        }
        for interface in class.interfaces() {
            add(*interface, out);
        }
    }
    let mut out = Vec::new();
    add(class, &mut out);
    out
}

pub(crate) fn same_params(a: &hir::Function, b: &hir::Function) -> bool {
    let classes = |f: &hir::Function| f.params.iter().map(|p| p.class).collect::<Vec<_>>();
    classes(a) == classes(b)
}

/// Whether a property made this method to read it.
fn is_getter(method: &hir::Method) -> bool {
    matches!(method.action, Action::Get(_))
}

fn is_record(class: Class) -> bool {
    class.definition().is_some_and(|class| class.is_record)
}
