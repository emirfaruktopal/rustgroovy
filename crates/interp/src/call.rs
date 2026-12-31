//! Calls of methods and closures.
//!
//! The arguments of a call are on top of the stack, from `start` on. A call
//! leaves the stack in an unspecified state, so that the caller cuts it off.

use rustgroovy_runtime::{
    Choice, Class, ClosureKind, Fault, Heap, Host, Json, Object, Result, Signature, Value, cast,
    cast_argument, collects, has_method, is_assignable, map_get, map_put, missing_call,
    missing_function, missing_method, script_accepts_call, script_has_method, to_text,
};
use rustgroovy_sema::hir;
use rustgroovy_sema::is_closure_method;
use rustgroovy_stdlib::{call_method, sprintf};

use crate::object::{MethodRef, hook_variant};
use crate::{Interpreter, LINE_END, at};

/// A method or closure and the parameters that receive the arguments.
pub(crate) type Target<'a> = (&'a hir::Function, &'a [usize]);

impl<'a> Interpreter<'a> {
    /// Calls something with these arguments and cleans up.
    pub(crate) fn with_args<T>(
        &mut self,
        args: &[Value],
        call: impl FnOnce(&mut Self, usize) -> Result<T>,
    ) -> Result<T> {
        let start = self.stack.len();
        let kept = self.kept.len();
        let casts = self.casts.len();
        self.stack.extend_from_slice(args);
        let result = call(self, start)?;
        self.casts.truncate(casts);
        self.stack.truncate(start);
        self.kept.truncate(kept);
        Ok(result)
    }

    /// The arguments of a call, for functions that also need the interpreter.
    pub(crate) fn args(&self, start: usize) -> Vec<Value> {
        self.stack[start..].to_vec()
    }

    /// Calls `name(args)` in the code that runs.
    pub(crate) fn call_name(
        &mut self,
        name: &str,
        functions: &[usize],
        start: usize,
    ) -> Result<Value> {
        let closure = self.closure;
        if closure == Value::Null
            && let Some(class) = self.class
        {
            let target = self
                .static_beside_category(class, name)
                .unwrap_or(self.this);
            return self.call_direct(target, name, start);
        }
        if let Some(value) = self.call_category_in_closure(closure, name, start)? {
            return Ok(value);
        }
        let named;
        let functions = if self.program.kept.is_some() {
            named = self.functions_named(name);
            &named
        } else {
            functions
        };
        let result = if self.has_plain_scope(closure) {
            self.call_script(name, functions, start)?
        } else {
            self.call_in_closure(closure, name, start)?
        };
        let result = match result {
            None if closure != Value::Null => self.call_category(closure, name, start)?,
            result => result,
        };
        match result {
            Some(value) => Ok(value),
            None => Err(self.missing_name(closure, name, start)),
        }
    }

    /// `"$name"(args)`
    pub(crate) fn call_computed_name(&mut self, name: &str, start: usize) -> Result<Value> {
        if self.closure != Value::Null && is_closure_method(name) {
            return self.call_value(self.closure, name, start);
        }
        if self.closure != Value::Null
            && let Some(value) = self.call_category(self.closure, name, start)?
        {
            return Ok(value);
        }
        if self.closure == Value::Null && self.class.is_some() {
            return self.call_direct(self.this, name, start);
        }
        let functions = match self.class {
            Some(_) => Vec::new(),
            None => self.functions_named(name),
        };
        self.call_name(name, &functions, start)
    }

    /// Calls a method of the script, or a closure in one of its variables.
    /// Returns `None` if there is neither.
    fn call_script(
        &mut self,
        name: &str,
        functions: &[usize],
        start: usize,
    ) -> Result<Option<Value>> {
        if let Some(value) = self.call_category(Value::Script, name, start)? {
            return Ok(Some(value));
        }
        if !functions.is_empty()
            && let Some((function, used)) = self.choose_function(functions, start)?
        {
            let args = &self.stack[start..];
            if *self.built_in[functions[0]].get_or_init(|| script_has_method(name))
                && script_accepts_call(&self.state.heap, name, args)
            {
                let feature = format!("overloading the built-in method {name}()");
                return Err(Fault::unsupported(feature));
            }
            return self
                .run(function, used, start, Value::Null, Value::Script)
                .map(Some);
        }
        if let Some(result) = self.print_call(name, start)? {
            return Ok(Some(result));
        }
        if !functions.is_empty()
            && let [list] = self.stack[start..]
            && list.is(&self.state.heap, Class::List)
            && !script_accepts_call(&self.state.heap, name, &[list])
        {
            // The items of a single list can be the arguments.
            let items = rustgroovy_runtime::items_of(self, list)?;
            let found = self.with_args(&items, |this, start| {
                let Some((function, used)) = this.choose_function(functions, start)? else {
                    return Ok(None);
                };
                this.check_unpacked(function, used, start)?;
                this.run(function, used, start, Value::Null, Value::Script)
                    .map(Some)
            })?;
            if found.is_some() {
                return Ok(found);
            }
        }
        let global = self.state.names.iter().position(|global| global == name);
        if let Some(value) = global.and_then(|index| self.state.globals[index])
            && value.is(&self.state.heap, Class::Closure)
            && !script_accepts_call(&self.state.heap, name, &self.stack[start..])
        {
            return self.call_closure(value, start, "doCall").map(Some);
        }
        self.call_script_rest(name, start)
    }

    /// The rest of `call_script`, apart so that the common calls stay fast.
    #[inline(never)]
    fn call_script_rest(&mut self, name: &str, start: usize) -> Result<Option<Value>> {
        if script_accepts_call(&self.state.heap, name, &self.stack[start..]) {
            if name == "use" {
                return self.use_categories(start).map(Some);
            }
            return Ok(None);
        }
        if let Some(value) = self.call_added(Value::Script, name, start, &|_| false)? {
            return Ok(Some(value));
        }
        if let Some(value) = self.call_category_unpacked(Value::Script, name, start)? {
            return Ok(Some(value));
        }
        let array = self.args_array(start);
        self.call_script_hook("methodMissing", name, Some(array))
    }

    /// Calls `methodMissing` or `propertyMissing` of the script. Returns
    /// `None` if it has no such method.
    pub(crate) fn call_script_hook(
        &mut self,
        hook: &str,
        name: &str,
        value: Option<Value>,
    ) -> Result<Option<Value>> {
        let program = self.program;
        let found = self.functions_named(hook).into_iter().find_map(|index| {
            let function = &program.functions[index];
            Some((function, hook_variant(function, value.is_some())?))
        });
        let Some((function, used)) = found else {
            return Ok(None);
        };
        let top = self.push_hook_args(name, value);
        let result = self.run(function, used, top, Value::Null, Value::Script);
        self.stack.truncate(top);
        result.map(Some)
    }

    /// `print`, `println`, `printf` and `sprintf`, which every value has.
    pub(crate) fn print_call(&mut self, name: &str, start: usize) -> Result<Option<Value>> {
        if !matches!(name, "print" | "println" | "printf" | "sprintf") {
            return Ok(None);
        }
        let args = self.args(start);
        let mut text = match (name, &args[..]) {
            ("print" | "println", &[value]) => to_text(self, value)?.to_output(),
            ("println", []) => String::new(),
            ("printf" | "sprintf", [format, args @ ..]) if format.is_text(&self.state.heap) => {
                let text = sprintf(self, *format, args)?;
                if name == "sprintf" {
                    return Ok(Some(self.state.heap.string(text)));
                }
                text
            }
            _ => return Ok(None),
        };
        if name == "println" {
            text.push_str(LINE_END);
        }
        self.print(&text);
        Ok(Some(Value::Null))
    }

    /// The parameters that receive the arguments, if a method has no variants
    /// and accepts them. This is the common case and quicker than choosing.
    pub(crate) fn only_variant<'f>(
        &self,
        function: &'f hir::Function,
        start: usize,
    ) -> Option<&'f [usize]> {
        let [used] = &function.overloads[..] else {
            return None;
        };
        if self.has_casts(start) {
            return None;
        }
        let args = &self.stack[start..];
        let accepts = |(&param, arg): (&usize, &Value)| {
            let param = function.params[param].class;
            let class = arg.class(&self.state.heap);
            // Whether null fits can depend on a cast.
            param == Class::Object || (class.is_some() && is_assignable(param, class))
        };
        (used.len() == args.len() && used.iter().zip(args).all(accepts)).then_some(used)
    }

    /// Finds the method for a call without a receiver.
    fn choose_function(&mut self, functions: &[usize], start: usize) -> Result<Option<Target<'a>>> {
        let program = self.program;
        if let [index] = functions
            && let function = &program.functions[*index]
            && let Some(used) = self.only_variant(function, start)
        {
            return Ok(Some((function, used)));
        }
        let mut overloads: Vec<Target<'a>> = functions
            .iter()
            .flat_map(|&index| {
                let function = &program.functions[index];
                function
                    .overloads
                    .iter()
                    .map(move |used| (function, &used[..]))
            })
            .collect();
        // The order only matters for null.
        if self.stack[start..].contains(&Value::Null) {
            overloads.sort_by_cached_key(sorted_by);
        }
        let params: Vec<_> = overloads.iter().map(param_classes).collect();
        let params: Vec<&[Class]> = params.iter().map(|params| &params[..]).collect();
        let mut choice = self.choose(&params, start)?;
        if choice == Choice::None && self.drop_casts(start) {
            choice = self.choose(&params, start)?;
        }
        match choice {
            Choice::Method(index) => Ok(Some(overloads[index])),
            Choice::None => Ok(None),
            Choice::Ambiguous => self.refuse("calls that several methods accept equally well"),
        }
    }

    pub(crate) fn refuse<T>(&self, feature: &str) -> Result<T> {
        Err(Fault::unsupported(feature))
    }

    /// Runs the code of a method or closure. `this` is ignored for a closure.
    pub(crate) fn run(
        &mut self,
        function: &'a hir::Function,
        used: &[usize],
        start: usize,
        closure: Value,
        this: Value,
    ) -> Result<Value> {
        if let Some(&last) = used.last()
            && function.params[last].class.element().is_some()
        {
            self.collect_rest(function, used, start)?;
        }
        let args = self.stack.len() - start;
        let code = self.code_of(&function.body)?;
        let returned = self.in_frame(code.registers, closure, this, function.class, |this| {
            for (index, param) in function.params.iter().enumerate() {
                let value = match used.iter().position(|&used| used == index) {
                    Some(arg) if arg < args => {
                        let value = this.stack[start + arg];
                        cast_argument(this, value, param.class)?
                    }
                    // A missing argument is null.
                    Some(_) => cast_argument(this, Value::Null, param.class)?,
                    None => Value::Null,
                };
                this.declare(param.slot, param.shared, value);
            }
            this.add_defaults(function, used)?;
            this.stack.resize(this.base + code.registers, Value::Null);
            this.run_code(code)
        })?;
        if let Some((value, _)) = returned {
            // Converting it can run code of the script.
            self.stack.push(value);
        }
        match (function.returns, returned) {
            // Closures are fast enough for this shortcut to show.
            (hir::Returns::Value(Class::Object), Some((value, _))) => Ok(value),
            (returns, returned) => self.returned(returns, returned),
        }
    }

    /// Gives the parameters without an argument their default values.
    ///
    /// Groovy compiles a method for each number of arguments, which calls the
    /// one with all parameters. So the default values share the variables of
    /// that method, and the code gets copies of what it passes on.
    fn add_defaults(&mut self, function: &'a hir::Function, used: &[usize]) -> Result<()> {
        let params = &function.params;
        let default_of = |index: usize| {
            let default = params[index].default.as_ref();
            default.filter(|_| !used.contains(&index))
        };
        if (0..params.len()).all(|index| default_of(index).is_none()) {
            return Ok(());
        }
        let kept = self.kept.len();
        // Those that other default values use are variables, and come first.
        let mut known = Vec::new();
        for default in (0..params.len()).filter_map(default_of) {
            for slot in &default.uses {
                let index = params.iter().position(|param| param.slot == *slot);
                if let Some(index) = index
                    && let Some(needed) = default_of(index)
                    && !known.contains(&index)
                {
                    let param = &params[index];
                    let value = self.default_value(needed, param.class)?;
                    self.store(param.slot, param.shared, value);
                    known.push(index);
                }
            }
        }
        let mut values = Vec::with_capacity(params.len());
        for (index, param) in params.iter().enumerate() {
            let value = match default_of(index) {
                Some(default) if !known.contains(&index) => {
                    self.default_value(default, param.class)?
                }
                _ => self.load(param.slot, param.shared),
            };
            self.kept.push(value);
            values.push(value);
        }
        for (param, value) in params.iter().zip(values) {
            self.declare(param.slot, param.shared, value);
        }
        self.kept.truncate(kept);
        Ok(())
    }

    fn default_value(&mut self, default: &'a hir::Default, class: Class) -> Result<Value> {
        let code = self.code_of(&default.body)?;
        // Its temporary values are where those of the method will be.
        self.stack.resize(self.base + code.registers, Value::Null);
        let returned = self.run_code(code)?;
        let (value, span) = returned.expect("a default value is returned");
        cast(self, value, class).map_err(at(span))
    }

    /// Replaces the arguments for a parameter such as `Object... rest` by an
    /// array unless there is one already.
    fn collect_rest(
        &mut self,
        function: &'a hir::Function,
        used: &[usize],
        start: usize,
    ) -> Result<()> {
        let last = used.last().map(|&param| function.params[param].class);
        if last.and_then(Class::element).is_none() {
            return Ok(());
        }
        let params = param_classes(&(function, used));

        let args = self.arguments(start);
        if !collects(&params, &args) {
            return Ok(());
        }
        let from = start + params.len() - 1;
        let list = self.args(from);
        let list = self.state.heap.list(list);
        self.stack.push(list);
        let array = cast(self, list, params[params.len() - 1])?;
        self.stack.truncate(from);
        self.stack.push(array);
        Ok(())
    }

    /// Runs code with its own local variables and goes back to the code that
    /// runs now, also if it fails.
    pub(crate) fn in_frame<T>(
        &mut self,
        slots: usize,
        closure: Value,
        this: Value,
        class: Option<usize>,
        code: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        self.check_stack()?;
        let caller = (self.base, self.closure, self.this, self.class);
        let top = self.stack.len();
        let this = match closure.as_closure(&self.state.heap) {
            Some(closure) => closure.this,
            None => this,
        };
        // The variables that hold the closure can change while it runs.
        self.stack.extend([closure, this]);
        self.safepoint();
        self.enter(slots);
        (self.closure, self.this, self.class) = (closure, this, class);
        let heap = &self.state.heap;
        let captured = match closure.as_closure(heap) {
            Some(code) => match &code.kind {
                ClosureKind::Code { captured, .. } => Some(captured.clone()),
                _ => None,
            },
            None => this
                .as_instance(heap)
                .filter(|object| object.class.index() == class)
                .map(|object| object.captured.clone()),
        };
        if let Some(captured) = captured {
            self.stack[self.base..][..captured.len()].copy_from_slice(&captured);
        }
        let result = code(self);
        (self.base, self.closure, self.this, self.class) = caller;
        self.stack.truncate(top);
        result
    }

    /// Calls a closure. `name` is what the script calls, for the message.
    pub(crate) fn call_closure(&mut self, value: Value, start: usize, name: &str) -> Result<Value> {
        let Some(closure) = value.as_closure(&self.state.heap) else {
            let args = self.args(start);
            return Err(missing_method(self, value, name, &args));
        };
        if let ClosureKind::Code { index, .. } = closure.kind {
            return self.call_code(value, index, start, name);
        }
        self.check_stack()?;
        self.stack.push(value);
        let args = self.stack[start..self.stack.len() - 1].to_vec();
        match closure_kind(self, value) {
            ClosureKind::Code { .. } => unreachable!("handled above"),
            ClosureKind::Curried {
                closure,
                args: curried,
                at,
            } => {
                let all = self.with_curried(closure, &curried, at, &args)?;
                self.call(closure, &all)
            }
            ClosureKind::Composed(first, second) => {
                let between = self.call(first, &args)?;
                self.stack.push(between);
                self.call(second, &[between])
            }
            ClosureKind::Memoized(closure, results) => {
                let key = self.state.heap.list(args.clone());
                self.stack.push(key);
                if let Some(known) = map_get(self, results, key)? {
                    return Ok(known);
                }
                let result = self.call(closure, &args)?;
                self.stack.push(result);
                map_put(self, results, key, result)?;
                Ok(result)
            }
            ClosureKind::Proxy(class, closure) => {
                let demands = self.demands(class);
                let [demand] = &demands[..] else {
                    return self.refuse("calling an object made from a closure here");
                };
                self.call_demand(demand, closure, &args)
            }
            ClosureKind::Trampoline(closure) => {
                let mut result = self.call(closure, &args)?;
                while let Some(next) = result.as_closure(&self.state.heap)
                    && let ClosureKind::Trampoline(next) = next.kind
                {
                    result = self.call(next, &[])?;
                }
                Ok(result)
            }
            ClosureKind::Method(owner, method) => self.with_args(&args, |this, start| {
                if let Value::Class(class) = owner
                    && let [object, rest @ ..] = &args[..]
                    && object.is(&this.state.heap, class)
                    && has_method(&this.state.heap, *object, &method, rest)
                {
                    // A static method goes first.
                    return match call_method(this, owner, &method, &args) {
                        Err(fault) if !matches!(*fault, Fault::Located(_)) => {
                            this.invoke(*object, &method, rest)
                        }
                        result => result,
                    };
                }
                this.call_direct(owner, &method, start)
            }),
        }
    }

    /// Runs the code of a closure that takes its arguments as they are.
    fn run_closure(
        &mut self,
        closure: Value,
        function: &'a hir::Function,
        start: usize,
        shared: usize,
    ) -> Result<Value> {
        let code = self.code_of(&function.body)?;
        self.check_stack()?;
        let (base, scope) = (self.base, self.scope());
        let top = self.stack.len();
        // The variables that hold the closure can change while it runs.
        self.stack.push(closure);
        self.enter(code.registers);
        self.stack.copy_within(start..top, self.base + shared);
        let this = self.share(closure, self.base);
        self.set_scope((closure, this, function.class));
        self.safepoint();
        let result = self.run_code(code);
        self.base = base;
        self.set_scope(scope);
        self.stack.truncate(top);
        match (function.returns, result?) {
            // Closures are fast enough for this shortcut to show.
            (hir::Returns::Value(Class::Object), Some((value, _))) => Ok(value),
            (returns, returned) => self.returned(returns, returned),
        }
    }

    fn call_code(
        &mut self,
        closure: Value,
        index: usize,
        start: usize,
        name: &str,
    ) -> Result<Value> {
        if let Some(value) = self.try_code(closure, index, start)? {
            return Ok(value);
        }
        let own: Vec<_> = signatures(&self.program.closures[index].function).collect();
        let args = self.args(start);
        Err(missing_call(self, closure, &own, name, &args))
    }

    /// Runs the code of a closure if it takes the arguments.
    fn try_code(&mut self, closure: Value, index: usize, start: usize) -> Result<Option<Value>> {
        let args = self.stack.len() - start;
        if !self.has_casts(start)
            && let Some((function, shared)) = self.closure_at(closure, start, args)
        {
            return self.run_closure(closure, function, start, shared).map(Some);
        }
        let function = &self.program.closures[index].function;
        let used = &function.overloads[0];
        let mut params = function.params.iter();
        if (args == used.len() || (args == 0 && used.len() == 1))
            && params.all(|param| param.class == Class::Object)
        {
            // Null stands for a missing argument.
            let used = match &function.overloads[..] {
                [_, rest @ ..]
                    if args == 0
                        && function.params.first().is_some_and(|p| p.default.is_some()) =>
                {
                    rest.last().unwrap_or(used)
                }
                _ => used,
            };
            return self
                .run(function, used, start, closure, Value::Null)
                .map(Some);
        }
        if let Some(used) = self.choose_params(function, start)? {
            return self
                .run(function, used, start, closure, Value::Null)
                .map(Some);
        }
        if let [list] = self.stack[start..]
            && list.is(&self.state.heap, Class::List)
        {
            // The items of a single list can be the arguments.
            let items = rustgroovy_runtime::items_of(self, list)?;
            let start = self.stack.len();
            self.stack.extend(items);
            if let Some(used) = self.choose_params(function, start)? {
                self.check_unpacked(function, used, start)?;
                return self
                    .run(function, used, start, closure, Value::Null)
                    .map(Some);
            }
            self.stack.truncate(start);
        }
        if self.stack[start..] == [Value::Null] && !self.has_casts(start) {
            return Err(Fault::bare("java.lang.NullPointerException"));
        }
        Ok(None)
    }

    /// Fails unless Java itself accepts the items of a list as the arguments.
    /// Groovy does not convert or collect them.
    pub(crate) fn check_unpacked(
        &self,
        function: &hir::Function,
        used: &[usize],
        start: usize,
    ) -> Result<()> {
        let args = &self.stack[start..];
        if args.len() != used.len() {
            return Err(Fault::illegal_argument(format!(
                "wrong number of arguments: {} expected: {}",
                args.len(),
                used.len()
            )));
        }
        let mut given = used.iter().zip(args);
        if !given
            .all(|(&param, &arg)| fits_in_java(&self.state.heap, arg, function.params[param].class))
        {
            return Err(Fault::illegal_argument("argument type mismatch"));
        }
        Ok(())
    }

    fn choose_params(
        &self,
        function: &'a hir::Function,
        start: usize,
    ) -> Result<Option<&'a [usize]>> {
        if let Some(used) = self.only_variant(function, start) {
            return Ok(Some(used));
        }
        let overloads: Vec<Target<'a>> = function
            .overloads
            .iter()
            .map(|used| (function, &used[..]))
            .collect();
        let params: Vec<_> = overloads.iter().map(param_classes).collect();
        let params: Vec<&[Class]> = params.iter().map(|params| &params[..]).collect();
        match self.choose(&params, start)? {
            Choice::Method(index) => Ok(Some(overloads[index].1)),
            Choice::None => Ok(None),
            Choice::Ambiguous => self.refuse("calls that several closures accept equally well"),
        }
    }

    /// Calls `receiver.name(args)` as the code that runs does it. Private
    /// methods of its class are used before those of a subclass, and for
    /// objects of a subclass all methods before those that `metaClass` added.
    /// They only compete with those of categories.
    pub(crate) fn call_direct(
        &mut self,
        receiver: Value,
        name: &str,
        start: usize,
    ) -> Result<Value> {
        let index = receiver
            .as_instance(&self.state.heap)
            .and_then(|object| object.class.index());
        if let Some(index) = index {
            let own = self.replaced_private(index, name);
            if !own.is_empty()
                && let Some(value) = self.call_own(receiver, &own, false, name, start)?
            {
                return Ok(value);
            }
            if !self.state.meta.is_empty() && self.passes_over_added(receiver, index, name)? {
                self.check_casts(start)?;
                if let Some(value) = self.call_declared(receiver, index, name, start)? {
                    return Ok(value);
                }
                self.drop_casts(start);
            }
        }
        self.call_value(receiver, name, start)
    }

    /// Calls a method that a class of the script or the library declares, if
    /// one accepts the arguments.
    fn call_declared(
        &mut self,
        receiver: Value,
        index: usize,
        name: &str,
        start: usize,
    ) -> Result<Option<Value>> {
        let methods = self.methods(index, name, false);
        if methods.own.is_empty() {
            if !has_method(&self.state.heap, receiver, name, &self.stack[start..]) {
                return Ok(None);
            }
            return match self.call_category_beside(receiver, &[], name, start, false)? {
                None => self.call_library(receiver, name, start).map(Some),
                found => Ok(found),
            };
        }
        self.call_own(receiver, &methods.own, methods.in_library, name, start)
    }

    /// Calls one of these methods of the receiver or one of a category.
    fn call_own(
        &mut self,
        receiver: Value,
        own: &[MethodRef],
        in_library: bool,
        name: &str,
        start: usize,
    ) -> Result<Option<Value>> {
        let call = |this: &mut Self, start, unpacked| {
            if let Some(value) = this.call_category_beside(receiver, own, name, start, unpacked)? {
                return Ok(Some(value));
            }
            if !unpacked && !this.state.meta.is_empty() {
                this.check_added_beside_private(receiver, name, start)?;
            }
            this.call_candidates(receiver, own, in_library, name, start, unpacked)
        };
        if let Some(value) = call(self, start, false)? {
            return Ok(Some(value));
        }
        let &[list] = &self.stack[start..] else {
            return Ok(None);
        };
        if !list.is(&self.state.heap, Class::List) {
            return Ok(None);
        }
        let items = rustgroovy_runtime::items_of(self, list)?;
        self.with_args(&items, |this, start| call(this, start, true))
    }

    /// Calls `receiver.name(args)`.
    pub(crate) fn call_value(
        &mut self,
        receiver: Value,
        name: &str,
        start: usize,
    ) -> Result<Value> {
        if self.own_class(receiver).is_some() {
            return match self.call_member(receiver, name, start)? {
                Some(value) => Ok(value),
                None => Err(self.missing_member(receiver, name, start)),
            };
        }
        if let Some((class, closure)) = receiver.as_proxy(&self.state.heap) {
            return match self.call_proxy(receiver, class, closure, name, start)? {
                Some(value) => Ok(value),
                None => self.call_any_proxy(receiver, name, start),
            };
        }
        match self.state.heap.object(receiver) {
            Some(Object::MetaClass { .. }) => return self.refuse("calling methods of a metaclass"),
            _ if receiver == Value::Script => {
                if let ("is", &[other]) = (name, &self.stack[start..]) {
                    return Ok(Value::Boolean(other == Value::Script));
                }
                let functions = self.functions_named(name);
                return match self.call_script(name, &functions, start)? {
                    Some(value) => Ok(value),
                    None => Err(self.missing_name(Value::Null, name, start)),
                };
            }
            Some(Object::Closure(closure))
                if matches!(name, "curry" | "rcurry" | "ncurry")
                    && let ClosureKind::Code { index, .. } = closure.kind
                    && let Some(last) = self.program.closures[index].function.params.last()
                    && last.class.element().is_some() =>
            {
                return self.refuse("currying a closure with a variable number of parameters");
            }
            Some(Object::Closure(closure))
                if (matches!(name, "rcurry" | "ncurry")
                    || (name == "curry" && self.stack.len() - start > closure.max_params))
                    && let ClosureKind::Method(owner, method) = &closure.kind
                    && self
                        .pointed_methods(*owner, method)
                        .iter()
                        .any(|(method, _)| {
                            let last = method.params.last();
                            last.is_some_and(|last| last.class.element().is_some())
                        }) =>
            {
                return self.refuse("currying a method with a variable number of parameters");
            }
            Some(Object::Closure(_)) if name == "run" && start == self.stack.len() => {
                self.call_closure(receiver, start, "doCall")?;
                return Ok(Value::Null);
            }
            Some(Object::Closure(_)) if matches!(name, "call" | "doCall") => {
                return self.call_closure(receiver, start, name);
            }
            Some(Object::Closure(_))
                if !has_method(&self.state.heap, receiver, name, &self.stack[start..]) =>
            {
                if let Some(value) = self.call_category(receiver, name, start)? {
                    return Ok(value);
                }
                return match self.call_in_closure(receiver, name, start)? {
                    Some(value) => Ok(value),
                    None => Err(self.missing_name(receiver, name, start)),
                };
            }
            Some(Object::Map(_) | Object::MapWithDefault { .. }) => {
                if let Some(value) = self.call_library_added(receiver, name, start)? {
                    return Ok(value);
                }
                if let Some(value) = self.call_in_map(receiver, name, start)? {
                    return Ok(value);
                }
            }
            _ => {}
        }
        if let Some(value) = self.call_library_added(receiver, name, start)? {
            return Ok(value);
        }
        if self.java_class(receiver).is_some() {
            return match self.call_java(receiver, name, start)? {
                Some(value) => Ok(value),
                None => Err(self.missing_java(receiver, name)),
            };
        }
        // Such as `List.of`.
        if let Value::Class(class) = receiver
            && class.is_interface()
            && class.index().is_none()
            && self.state.java.is_some()
            && let Some(value) = self.call_java_interface(class, name, start)?
        {
            return Ok(value);
        }
        if let (Value::Class(Class::String), "valueOf", [Value::Null]) =
            (receiver, name, &self.stack[start..])
            && let Some((_, class)) = self.casts.iter().find(|(at, _)| *at == start)
            && let Some(fault) = null_text(*class)
        {
            return Err(fault);
        }
        let args = self.args(start);
        call_method(self, receiver, name, &args)
    }

    /// Calls a method that `metaClass` added for a value of a library.
    fn call_library_added(
        &mut self,
        receiver: Value,
        name: &str,
        start: usize,
    ) -> Result<Option<Value>> {
        if let Some(value) = self.call_category(receiver, name, start)? {
            return Ok(Some(value));
        }
        if receiver == Value::Null {
            return Ok(None);
        }
        let has_own =
            |this: &Self| has_method(&this.state.heap, receiver, name, &this.stack[start..]);
        if let Some(value) = self.call_added(receiver, name, start, &has_own)? {
            return Ok(Some(value));
        }
        if let Some(value) = self.call_category_unpacked(receiver, name, start)? {
            return Ok(Some(value));
        }
        if let Some(value) = self.call_added_unpacked(receiver, name, start)? {
            return Ok(Some(value));
        }
        // A GString passes calls that it does not know on to its String. Its
        // closures only run if that has such a method.
        if receiver.class(&self.state.heap) != Some(Class::GStringImpl)
            || !self.has_added_to_string(name)?
            || has_own(self)
        {
            return Ok(None);
        }
        let text = self.text_of(receiver, false)?;
        self.kept.push(text);
        self.call_library_added(text, name, start)
    }

    /// Whether `metaClass` or a category in use adds a method to `String`.
    fn has_added_to_string(&self, name: &str) -> Result<bool> {
        Ok(self.is_added_to(Class::String, name)
            || self.has_category_method(name, Class::String)?)
    }

    /// Calls the closure in a map that acts as a method, if it takes the
    /// arguments.
    fn call_in_map(&mut self, map: Value, name: &str, start: usize) -> Result<Option<Value>> {
        if has_method(&self.state.heap, map, name, &self.stack[start..]) {
            return Ok(None);
        }
        let key = self.state.heap.string(name);
        let value = match map_get(self, map, key)? {
            Some(value) => value,
            None => self.with_args(&[key], |this, _| call_method(this, map, "get", &[key]))?,
        };
        if value.as_closure(&self.state.heap).is_none() {
            return Ok(None);
        }
        self.try_closure(value, start)
    }

    /// Calls a closure that acts as a method, if it takes the arguments. Like
    /// Groovy, this does not look into closures such as composed ones.
    pub(crate) fn try_closure(&mut self, closure: Value, start: usize) -> Result<Option<Value>> {
        let checks_args = match closure.as_closure(&self.state.heap).map(|code| &code.kind) {
            Some(&ClosureKind::Code { index, .. }) => return self.try_code(closure, index, start),
            Some(&ClosureKind::Curried {
                closure,
                args: ref curried,
                at,
            }) => {
                let all = self.with_curried(closure, curried, at, &self.stack[start..])?;
                return self.with_args(&all, |this, start| this.try_closure(closure, start));
            }
            Some(&ClosureKind::Method(owner, _)) => owner.as_closure(&self.state.heap).is_none(),
            _ => false,
        };
        let (top, kept, casts) = (self.stack.len(), self.kept.len(), self.casts.len());
        match self.call_closure(closure, start, "doCall") {
            Err(fault) if checks_args && is_unplaced_missing_method(&fault) => {
                self.stack.truncate(top);
                self.kept.truncate(kept);
                self.casts.truncate(casts);
                Ok(None)
            }
            result => result.map(Some),
        }
    }

    /// The arguments for a closure that was curried.
    fn with_curried(
        &self,
        closure: Value,
        curried: &[Value],
        at: i32,
        args: &[Value],
    ) -> Result<Vec<Value>> {
        let inner = closure.as_closure(&self.state.heap);
        let count = curried.len() + args.len();
        let index = match usize::try_from(at) {
            Ok(index) if args.len() < index => {
                return Err(Fault::illegal_argument(format!(
                    "When currying expected at least {index} argument(s) to be supplied \
                     before known curried arguments but found {}",
                    args.len()
                )));
            }
            Ok(index) => index,
            Err(_) => inner
                .map_or(0, |inner| inner.max_params)
                .saturating_sub(at.unsigned_abs() as usize),
        };
        let index = index.min(count.saturating_sub(1)).min(args.len());
        let mut all = args[..index].to_vec();
        all.extend(curried);
        all.extend(&args[index..]);
        Ok(all)
    }

    pub(crate) fn functions_named(&self, name: &str) -> Vec<usize> {
        let functions = self.program.functions.iter().enumerate();
        let named = functions.filter(|(_, function)| function.name == name);
        named.map(|(index, _)| index).collect()
    }

    /// Calls a method that a closure finds through its owner or delegate.
    fn call_in_closure(
        &mut self,
        closure: Value,
        name: &str,
        start: usize,
    ) -> Result<Option<Value>> {
        if closure == Value::Null {
            let functions = self.functions_named(name);
            return self.call_script(name, &functions, start);
        }
        self.check_stack()?;
        let args = self.args(start);
        let [first, second] = self.targets(closure);
        let only_delegate = self.strategy(closure) == 3;
        for target in [first, second] {
            if target == Value::Null || target == closure {
                continue;
            }
            let found = self.with_args(&args, |this, to| {
                this.copy_casts(start, to);
                this.try_call(target, name, to, only_delegate)
            })?;
            if found.is_some() {
                return Ok(found);
            }
        }
        Ok(None)
    }

    /// Calls a method of an owner or delegate if it has one. Closures in a map
    /// count unless it is the only place to look.
    pub(crate) fn try_call(
        &mut self,
        target: Value,
        name: &str,
        start: usize,
        only_delegate: bool,
    ) -> Result<Option<Value>> {
        if target == Value::Script {
            let functions = self.functions_named(name);
            if let Some(value) = self.call_script(name, &functions, start)? {
                return Ok(Some(value));
            }
            if script_accepts_call(&self.state.heap, name, &self.stack[start..]) {
                return Err(Fault::unsupported(format!(
                    "the method {name}() of scripts"
                )));
            }
            return Ok(None);
        }
        if let Some((class, closure)) = target.as_proxy(&self.state.heap) {
            return self.call_proxy(target, class, closure, name, start);
        }
        if target.as_closure(&self.state.heap).is_some() {
            return self.call_in_closure(target, name, start);
        }
        if self.own_class(target).is_some() {
            return self.call_member(target, name, start);
        }
        if let Some(value) = self.call_library_added(target, name, start)? {
            return Ok(Some(value));
        }
        if self.java_class(target).is_some() {
            return self.call_java(target, name, start);
        }
        if let Some(value) = self.print_call(name, start)? {
            return Ok(Some(value));
        }
        // Builders of JSON take every name.
        if let Some(Object::Json(Json::Builder(..) | Json::Delegate(_))) =
            self.state.heap.object(target)
        {
            return self.call_value(target, name, start).map(Some);
        }
        if has_method(&self.state.heap, target, name, &self.stack[start..]) {
            return self.call_value(target, name, start).map(Some);
        }
        if !only_delegate && target.is(&self.state.heap, Class::Map) {
            return self.call_in_map(target, name, start);
        }
        Ok(None)
    }

    /// The fault for a method that a closure, or the script for null, cannot
    /// find.
    fn missing_name(&mut self, closure: Value, name: &str, start: usize) -> Box<Fault> {
        let args = self.args(start);
        if let Some(code) = closure.as_closure(&self.state.heap) {
            let only_delegate = code.strategy == 3;
            let [first, second] = self.targets(closure);
            let target = if first == Value::Null { second } else { first };
            if target == Value::Script {
                return self.missing_name(Value::Null, name, start);
            }
            if target == Value::Null
                || target == closure
                || (only_delegate && target.as_closure(&self.state.heap).is_none())
            {
                return missing_call(self, closure, &[], name, &args);
            }
            if target.as_closure(&self.state.heap).is_some() {
                return self.missing_name(target, name, start);
            }
            if self.own_class(target).is_some() {
                return self.missing_member(target, name, start);
            }
            return missing_method(self, target, name, &args);
        }
        let own: Vec<_> = self.program.functions.iter().flat_map(signatures).collect();
        let class = self.options.class.clone();
        missing_function(self, &class, &own, name, &args)
    }
}

fn closure_kind(host: &dyn Host, value: Value) -> ClosureKind {
    let closure = value.as_closure(host.heap());
    closure.expect("a closure").kind.clone()
}

pub(crate) fn param_classes((function, used): &Target<'_>) -> Vec<Class> {
    let params = used.iter().map(|&param| function.params[param].class);
    params.collect()
}

/// What Groovy sorts the methods of a class by that have the same name.
pub(crate) fn sorted_by((function, used): &Target<'_>) -> (&'static str, usize, Vec<&'static str>) {
    let returned = match function.returns {
        hir::Returns::Void => "void",
        hir::Returns::Value(class) => class.name(),
    };
    let names = used
        .iter()
        .map(|&param| function.params[param].class.name());
    (returned, used.len(), names.collect())
}

/// The signatures of a method and of the variants with fewer parameters.
pub(crate) fn signatures(function: &hir::Function) -> impl Iterator<Item = Signature<'_>> {
    function.overloads.iter().map(|used| Signature {
        name: &function.name,
        params: used
            .iter()
            .map(|&param| function.params[param].class.name())
            .collect(),
    })
}

/// Whether Java itself accepts the argument for a parameter of this class.
fn fits_in_java(heap: &Heap, arg: Value, class: Class) -> bool {
    use Class::{PrimitiveDouble, PrimitiveFloat, PrimitiveInt, PrimitiveLong, PrimitiveShort};
    let Some(own) = arg.class(heap) else {
        return true;
    };
    own.extends(class.boxed())
        || match arg {
            Value::Byte(_) => matches!(
                class,
                PrimitiveShort | PrimitiveInt | PrimitiveLong | PrimitiveFloat | PrimitiveDouble
            ),
            Value::Short(_) | Value::Character(_) => matches!(
                class,
                PrimitiveInt | PrimitiveLong | PrimitiveFloat | PrimitiveDouble
            ),
            Value::Integer(_) => matches!(class, PrimitiveLong | PrimitiveFloat | PrimitiveDouble),
            Value::Long(_) => matches!(class, PrimitiveFloat | PrimitiveDouble),
            Value::Float(_) => class == PrimitiveDouble,
            _ => false,
        }
}

/// What `String.valueOf` throws for null of a class that has a variant of its
/// own.
fn null_text(class: Class) -> Option<Box<Fault>> {
    let method = match class {
        Class::Long => "longValue",
        Class::Float => "floatValue",
        Class::Double => "doubleValue",
        Class::Integer | Class::Short | Class::Byte | Class::Boolean | Class::Character => {
            "intValue"
        }
        _ if Some(class) == Class::PrimitiveChar.array_of() => {
            let message = "Cannot read the array length because \"value\" is null";
            return Some(Fault::null_pointer(message));
        }
        _ => return None,
    };
    Some(Fault::null_pointer(format!(
        "Cannot invoke \"java.lang.Number.{method}()\" because the return value of \
         \"sun.invoke.util.ValueConversions.primitiveConversion(sun.invoke.util.Wrapper, \
         Object, boolean)\" is null"
    )))
}

fn is_unplaced_missing_method(fault: &Fault) -> bool {
    matches!(
        fault,
        Fault::Exception {
            class: "groovy.lang.MissingMethodException",
            ..
        }
    )
}
