//! Categories: while the closure of `use` runs, the static methods of the
//! given classes act as methods of the values their first parameter takes.

use rustgroovy_ast::Visibility;
use rustgroovy_runtime::{
    Choice, Class, Fault, Host, Result, Value, capitalized, has_library_method, has_method,
    has_method_without_params, items_of, library_overloads,
};
use rustgroovy_sema::hir::Returns;

use crate::Interpreter;
use crate::call::param_classes;
use crate::meta::FIXED;
use crate::object::MethodRef;

/// A method that takes part in the choice while categories are in use.
struct Rival<'a> {
    /// The class, the method and the used parameters if a category has it.
    category: Option<(usize, usize, &'a [usize])>,
    /// The class whose objects have it.
    class: Class,
    /// Without the one for the receiver.
    params: Vec<Class>,
}

impl<'a> Interpreter<'a> {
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
    /// arguments from `start`. Returns `None` if there is none, or if the
    /// receiver has a method that fits the arguments better.
    pub(crate) fn call_category(
        &mut self,
        receiver: Value,
        name: &str,
        start: usize,
    ) -> Result<Option<Value>> {
        self.call_category_in_order(receiver, None, name, start, true, false)
    }

    /// Like `call_category`, but only these methods of the receiver compete.
    pub(crate) fn call_category_beside(
        &mut self,
        receiver: Value,
        own: &[MethodRef],
        name: &str,
        start: usize,
        unpacked: bool,
    ) -> Result<Option<Value>> {
        self.call_category_in_order(receiver, Some(own), name, start, true, unpacked)
    }

    /// Like `call_category`, but with the items of a single list as the
    /// arguments.
    pub(crate) fn call_category_unpacked(
        &mut self,
        receiver: Value,
        name: &str,
        start: usize,
    ) -> Result<Option<Value>> {
        let heap = &self.state.heap;
        let &[list] = &self.stack[start..] else {
            return Ok(None);
        };
        if self.categories.is_empty()
            || matches!(receiver, Value::Class(_))
            || !list.is(heap, Class::List)
            || has_method(heap, receiver, name, &[list])
        {
            return Ok(None);
        }
        let items = items_of(self, list)?;
        self.with_args(&items, |this, start| {
            this.call_category_in_order(receiver, None, name, start, true, true)
        })
    }

    /// Calls the method of a category in use that the closure whose code calls
    /// `name(args)` has. One for any object is left to its owner and delegate,
    /// unless it competes with `print` or `println`, which closures also have.
    pub(crate) fn call_category_in_closure(
        &mut self,
        closure: Value,
        name: &str,
        start: usize,
    ) -> Result<Option<Value>> {
        if !self.is_in_category(name) {
            return Ok(None);
        }
        let Some(class) = closure.class(&self.state.heap) else {
            return Ok(None);
        };
        let has_own = matches!(name, "print" | "println")
            && has_method(&self.state.heap, closure, name, &self.stack[start..]);
        match self.choose_category(closure, class, None, name, start, true)? {
            Some((index, method, _))
                if has_own
                    || self.code(index).methods[method].function.params[0].class
                        != Class::Object =>
            {
                self.call_category(closure, name, start)
            }
            _ if has_own => {
                // Those of closures call the one of the owner and return nothing.
                let mut owner = closure;
                while let Some(code) = owner.as_closure(&self.state.heap) {
                    owner = code.owner;
                }
                if self.try_call(owner, name, start, false)?.is_none() {
                    self.print_call(name, start)?;
                }
                Ok(Some(Value::Null))
            }
            _ => Ok(None),
        }
    }

    fn call_category_in_order(
        &mut self,
        receiver: Value,
        own: Option<&[MethodRef]>,
        name: &str,
        start: usize,
        last_wins: bool,
        unpacked: bool,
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
        let Some((index, method, used)) =
            self.choose_category(receiver, class, own, name, start, last_wins)?
        else {
            return Ok(None);
        };
        let top = self.stack.len();
        self.stack.push(receiver);
        self.stack.extend_from_within(start..top);
        let casts = self.casts.len();
        self.copy_casts(start, top + 1);
        let program = self.program;
        let function = &program.classes[index].methods[method].function;
        let checked = if unpacked {
            self.check_unpacked(function, used, top)
        } else {
            Ok(())
        };
        let category = Value::Class(self.code(index).class);
        let result = checked.and_then(|()| self.run_method(category, index, method, used, top));
        self.casts.truncate(casts);
        self.stack.truncate(top);
        result.map(Some)
    }

    /// The method of a category in use that fits the arguments best, with its
    /// class and the parameters that receive the receiver and the arguments.
    fn choose_category(
        &self,
        receiver: Value,
        class: Class,
        own: Option<&[MethodRef]>,
        name: &str,
        start: usize,
        last_wins: bool,
    ) -> Result<Option<(usize, usize, &'a [usize])>> {
        // Of methods with the same parameters the one of the last category
        // wins, but of getters and setters Groovy takes the first.
        let mut order = self.categories.clone();
        if last_wins {
            order.reverse();
        }
        let program = self.program;
        let mut rivals = Vec::new();
        for index in order {
            for method in self.category_methods(index, name, Some(class))? {
                let function = &program.classes[index].methods[method].function;
                for used in &function.overloads {
                    if let Some((_, rest)) = used.split_first() {
                        let own_self = function.params[0].class;
                        let chosen = Some((index, method, &used[..]));
                        self.add_rival(
                            &mut rivals,
                            chosen,
                            own_self,
                            param_classes(&(function, rest)),
                        )?;
                    }
                }
            }
        }
        if rivals.is_empty() {
            return Ok(None);
        }
        let Some(fitting) = self.choose_rival(&rivals, start)? else {
            return Ok(None);
        };
        let fitting = fitting.category;

        if let Some((index, is_class)) = self.own_class(receiver) {
            let methods = self.methods(index, name, is_class);
            let own = own.unwrap_or(&methods.own);
            // Static methods that a class declares, and private ones of traits
            // in their own code, are used whenever they accept the arguments.
            let mut first = Vec::new();
            for &(owner, method) in own {
                let code = &program.classes[owner];
                let method = &code.methods[method];
                if is_class && owner != index {
                    return self.refuse("a method of a category that a class inherits");
                }
                let is_hidden = method.visibility == Visibility::Private
                    && method.is_from_trait
                    && self.class == Some(owner);
                if is_class || is_hidden {
                    let function = &method.function;
                    let overloads = function.overloads.iter();
                    first.extend(overloads.map(|used| param_classes(&(function, &used[..]))));
                }
            }
            let first: Vec<&[Class]> = first.iter().map(|params| &params[..]).collect();
            if !first.is_empty() && self.choose(&first, start)? != Choice::None {
                return Ok(None);
            }
            for &(index, method) in own {
                let code = &program.classes[index];
                let method = &code.methods[method];
                let function = &method.function;
                let is_private = method.visibility == Visibility::Private;
                for used in &function.overloads {
                    let params = param_classes(&(function, used));
                    // Groovy replaces private methods whatever the category
                    // is for.
                    if is_private && rivals.iter().any(|rival| rival.params == params) {
                        continue;
                    }
                    self.add_rival(&mut rivals, None, code.class, params)?;
                }
            }
        }
        if receiver == Value::Script {
            for index in self.functions_named(name) {
                let function = &program.functions[index];
                for used in &function.overloads {
                    let params = param_classes(&(function, used));
                    if function.is_private && rivals.iter().any(|rival| rival.params == params) {
                        continue;
                    }
                    // The class of the script is more special than all that a
                    // category can name.
                    rivals.retain(|rival| rival.params != params);
                    rivals.push(Rival {
                        category: None,
                        class,
                        params,
                    });
                }
            }
        }
        if own.is_none() {
            for (above, params) in self.added_params(receiver, name)? {
                self.add_rival(&mut rivals, None, above, params)?;
            }
        }
        let is_alone = rivals.iter().all(|rival| rival.category.is_some());
        if is_alone && !has_library_method(class, name) {
            return Ok(fitting);
        }
        let args = &self.stack[start..];
        let library = library_overloads(class, &self.state.heap, name, args);
        for params in library.iter().flatten() {
            match rivals.iter().find(|rival| rival.params == *params) {
                None => rivals.push(Rival {
                    category: None,
                    class: Class::Object,
                    params: params.clone(),
                }),
                Some(rival)
                    if rival.category.is_none()
                        || rival.class == class
                        || rival.class.index().is_some() => {}
                Some(_) => {
                    return self.refuse(
                        "a method of a category that the value has for a more special class",
                    );
                }
            }
        }
        let Some(chosen) = self.choose_rival(&rivals, start)? else {
            return Ok(None);
        };
        let is_exact = |params: &[Class]| {
            params.len() == args.len()
                && params
                    .iter()
                    .zip(args)
                    .all(|(param, arg)| Some(param.boxed()) == arg.class(&self.state.heap))
        };
        if chosen.category.is_some()
            && library.is_none()
            && has_method(&self.state.heap, receiver, name, args)
            && !is_exact(&chosen.params)
        {
            if args.is_empty() && has_method_without_params(class, name) {
                return Ok(None);
            }
            return self
                .refuse("a method of a category that Groovy also has with other parameter types");
        }
        Ok(chosen.category)
    }

    /// Adds a method unless there is one with the same parameters for a class
    /// that is as special.
    fn add_rival(
        &self,
        rivals: &mut Vec<Rival<'a>>,
        category: Option<(usize, usize, &'a [usize])>,
        class: Class,
        params: Vec<Class>,
    ) -> Result<()> {
        let rival = Rival {
            category,
            class,
            params,
        };
        match rivals.iter_mut().find(|old| old.params == rival.params) {
            None => rivals.push(rival),
            Some(old) if self.is_subclass(old.class, class)? => {}
            Some(old) if self.is_subclass(class, old.class)? => *old = rival,
            Some(_) => {
                return self.refuse("methods of a category for unrelated classes of a value");
            }
        }
        Ok(())
    }

    fn choose_rival<'r>(
        &self,
        rivals: &'r [Rival<'a>],
        start: usize,
    ) -> Result<Option<&'r Rival<'a>>> {
        let params: Vec<&[Class]> = rivals.iter().map(|rival| &rival.params[..]).collect();
        match self.choose(&params, start)? {
            Choice::Method(chosen) => Ok(Some(&rivals[chosen])),
            Choice::None => Ok(None),
            Choice::Ambiguous => self.refuse("calls that several methods accept equally well"),
        }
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
        self.call_category_in_order(receiver, None, &getter, self.stack.len(), false, false)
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
        self.call_category_in_order(text, None, &getter, self.stack.len(), false, false)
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

    /// Whether a category in use has a method with this name for any class.
    /// Apart from the loop that runs the code, so that this stays fast.
    #[inline(never)]
    pub(crate) fn is_in_category(&self, name: &str) -> bool {
        self.categories.iter().any(|&index| {
            let mut methods = self.code(index).methods.iter();
            methods.any(|method| method.is_static && method.function.name == name)
        })
    }

    /// The class whose code runs if it only has static methods with this name
    /// and a category in use has one too. Groovy calls them without the object.
    pub(crate) fn static_beside_category(&self, class: usize, name: &str) -> Option<Value> {
        if !self.is_in_category(name) {
            return None;
        }
        let code = self.code(class);
        let named = code.methods.iter().filter(|m| m.function.name == name);
        let mut named = named.peekable();
        (named.peek().is_some() && named.all(|method| method.is_static))
            .then_some(Value::Class(code.class))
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
        let set = self.call_category_in_order(receiver, None, &setter, top, false, false);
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
}
