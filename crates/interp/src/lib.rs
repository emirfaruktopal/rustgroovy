//! Runs resolved scripts as bytecode.

mod assertion;
mod bytecode;
mod call;
mod category;
mod eval;
mod exec;
mod java;
mod java_collections;
mod machine;
mod meta;
mod names;
mod object;
mod proxy;

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::io::Write;
use std::rc::Rc;

use rustgroovy_ast::Literal;
use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_jvm::Jvm;
use rustgroovy_runtime::{Array, BigDecimal, Class, Fault, Heap, Host, Object, Text, Value};

use rustgroovy_sema::hir;

use rustgroovy_runtime::Result;

/// How to run a script.
#[derive(Debug, Clone)]
pub struct Options {
    /// The name of the script's class, which error messages mention.
    pub class: String,
    /// Bytes of stack that the script may use. The thread needs more than this.
    pub stack: usize,
    /// Collects garbage as often as possible, to find mistakes.
    pub always_collect: bool,
    /// What the script gets as `args`.
    pub args: Vec<String>,
}

/// What stays when a script ends, so that another one can go on with it.
#[derive(Debug, Default)]
pub struct State {
    heap: Heap,
    constants: Vec<Value>,
    /// The names of the variables that all methods share.
    names: Vec<String>,
    /// Their values. `None` until a variable is assigned.
    globals: Vec<Option<Value>>,
    /// The local variables outside of methods, if later code can use them.
    locals: Vec<Value>,
    /// The static fields of each class, once it is initialized.
    statics: Vec<Option<Vec<Value>>>,
    /// What scripts added through `metaClass`.
    meta: meta::Meta,
    java: Option<Rc<Jvm>>,
}

/// Runs a script that prints to `out`.
pub fn run(
    program: &hir::Program,
    options: &Options,
    out: &mut dyn Write,
) -> std::result::Result<(), Diagnostic> {
    State::default().run(program, options, out).map(drop)
}

impl State {
    /// Starts without any variables. The scripts can use the classes that
    /// `java` found for them.
    pub fn new(java: Option<Rc<Jvm>>) -> Self {
        Self {
            java,
            ..Self::default()
        }
    }

    /// The names of the variables that exist or were mentioned. A script that
    /// goes on with them is resolved with these names first.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// Runs a script with the variables of the ones before. Its constants,
    /// methods and closures must start with theirs. If more code can follow,
    /// this returns the value of the last expression as text.
    pub fn run(
        &mut self,
        program: &hir::Program,
        options: &Options,
        out: &mut dyn Write,
    ) -> std::result::Result<Option<Text>, Diagnostic> {
        if options.always_collect {
            self.heap.always_collect();
        }
        for literal in &program.constants[self.constants.len()..] {
            let value = constant(&mut self.heap, literal);
            self.constants.push(value);
        }
        for name in &program.globals[self.names.len()..] {
            self.names.push(name.clone());
        }
        self.globals.resize(self.names.len(), None);
        if program.kept.is_none() {
            let args = options
                .args
                .iter()
                .map(|arg| self.heap.string(arg.as_str()));
            let array = Array {
                class: Class::StringArray,
                items: args.collect(),
            };
            let args = self.heap.allocate(Object::Array(array));
            match self.names.iter().position(|name| name == "args") {
                Some(index) => self.globals[index] = Some(args),
                None => {
                    self.names.push("args".into());
                    self.globals.push(Some(args));
                }
            }
        }
        let codes: Vec<_> = (0..program.bodies).map(|_| OnceCell::new()).collect();
        let mut interpreter = Interpreter {
            program,
            codes: &codes,
            options,
            out,
            state: self,
            stack: Vec::new(),
            base: 0,
            closure: Value::Null,
            this: Value::Script,
            class: None,
            casts: Vec::new(),
            kept: Vec::new(),
            records: Vec::new(),
            categories: Vec::new(),
            category_getters: HashMap::new(),
            built_in: vec![OnceCell::new(); program.functions.len()],
            methods: vec![HashMap::new(); program.classes.len()].into(),
            stack_start: address_of_stack(),
            frames: 0,
            faults: Vec::new(),
        };
        if let Err(fault) = interpreter.initialize_fields() {
            return Err(interpreter.diagnostic(*fault));
        }
        let code = interpreter.code_of(&program.main);
        let slots = code
            .as_ref()
            .map_or(program.main.slots, |code| code.registers);
        interpreter.enter(slots);
        let old = interpreter.state.locals.len();
        let (stack, state) = (&mut interpreter.stack, &interpreter.state);
        stack[..old].copy_from_slice(&state.locals);
        let result = code.and_then(|code| interpreter.main(code));
        let result = result.map_err(|fault| interpreter.diagnostic(*fault));
        if let Some(kept) = program.kept {
            let mut locals = interpreter.stack[..kept].to_vec();
            if result.is_err() {
                // The code may not have reached some of the new variables.
                for local in &mut locals[old..] {
                    *local = interpreter
                        .heap_mut()
                        .allocate(Object::Variable(Value::Null));
                }
            }
            interpreter.state.locals = locals;
        }
        result
    }
}

/// Creates the value of a literal.
fn constant(heap: &mut Heap, literal: &Literal) -> Value {
    match literal {
        Literal::String(text) => heap.string(text.as_str()),
        Literal::BigInteger(digits) => {
            heap.big_integer(digits.parse().expect("the parser checked the digits"))
        }
        Literal::BigDecimal(digits) => {
            heap.big_decimal(BigDecimal::parse(digits).expect("the parser checked the digits"))
        }
        _ => unreachable!("other literals are not constants"),
    }
}

/// Roughly where the stack of this thread ends.
#[inline(never)]
fn address_of_stack() -> usize {
    let local = 0u8;
    std::ptr::from_ref(&local).addr()
}

struct Interpreter<'a> {
    program: &'a hir::Program,
    /// The bytecode of each body, once it ran. `None` inside if it is too large.
    codes: &'a [OnceCell<Option<bytecode::Code<'a>>>],
    options: &'a Options,
    out: &'a mut dyn Write,
    state: &'a mut State,
    /// The local variables of all running methods, each followed by values
    /// that are in use while something else is evaluated.
    stack: Vec<Value>,
    /// Where the local variables of the current method start.
    base: usize,
    /// The closure whose code runs, or null in a method.
    closure: Value,
    /// What `this` is in the code that runs.
    this: Value,
    /// The class whose code runs, or `None` for the script.
    class: Option<usize>,
    /// The arguments on the stack that are written as casts, by their places.
    casts: Vec<(usize, Class)>,
    /// Values that library methods still need.
    kept: Vec<Value>,
    /// The values of the parts of the running assertions, and the columns
    /// where their messages show them.
    records: Vec<(usize, Value)>,
    /// The classes of the categories in use, the last one first to try.
    categories: Vec<usize>,
    /// The method of a category that reads a property, by the capitalized name
    /// of the property. As in Groovy, the last `use` decides, also after its
    /// end, until the outermost one ends.
    category_getters: HashMap<String, String>,
    /// Whether Groovy also has a method with the name of each function.
    built_in: Vec<OnceCell<bool>>,
    /// The methods of each class that were looked up before, by name.
    methods: RefCell<Vec<HashMap<String, Vec<object::Lookup>>>>,
    stack_start: usize,
    /// How many calls run that do not need the stack of this thread.
    frames: usize,
    /// The faults that `finally` blocks interrupt, or `None` for those that
    /// started without one.
    faults: Vec<Option<Box<Fault>>>,
}

/// The stack that a call inside of bytecode counts for. It sets how deep
/// recursion can go.
const FRAME: usize = 2 << 10;

/// Adds the place to a fault that has none yet.
fn at(span: Span) -> impl Fn(Box<Fault>) -> Box<Fault> {
    move |fault| match *fault {
        Fault::Exception { class, message } => {
            Box::new(Diagnostic::exception(class, message, span)).into()
        }
        Fault::Unsupported(feature) => Box::new(Diagnostic::unsupported(feature, span)).into(),
        Fault::Thrown(value, None) => Box::new(Fault::Thrown(value, Some(span))),
        Fault::Located(_) | Fault::Thrown(..) => fault,
    }
}

impl<'a> Interpreter<'a> {
    /// Gives the variables with `@Field` their first values.
    fn initialize_fields(&mut self) -> Result<()> {
        let program = self.program;
        if program.fields.is_empty() {
            return Ok(());
        }
        for field in &program.fields {
            self.state.globals[field.global] = Some(Value::Null);
        }
        let code = self.code_of(&program.initializer)?;
        self.enter(code.registers);
        self.run_code(code)?;
        self.stack.clear();
        Ok(())
    }

    /// Runs the statements outside of methods. Returns the text of their value.
    fn main(&mut self, code: &'a bytecode::Code<'a>) -> Result<Option<Text>> {
        let Some((value, span)) = self.run_code(code)? else {
            return Ok(None);
        };
        if self.program.kept.is_none() {
            return Ok(None);
        }
        self.stack.push(value);
        let text = rustgroovy_runtime::to_text(self, value).map_err(at(span))?;
        Ok(Some(text))
    }

    /// What the script reports for a fault that ends it.
    fn diagnostic(&mut self, fault: Fault) -> Diagnostic {
        let (value, span) = match fault {
            Fault::Located(diagnostic) => return *diagnostic,
            Fault::Thrown(value, span) => (value, span.unwrap_or(Span::new(0, 0))),
            Fault::Exception { class, message } => {
                return Diagnostic::exception(class, message, Span::new(0, 0));
            }
            Fault::Unsupported(feature) => {
                return Diagnostic::unsupported(feature, Span::new(0, 0));
            }
        };
        self.stack.push(value);
        let class = rustgroovy_runtime::class_name(self, value);
        let message = match self.invoke(value, "getMessage", &[]) {
            Ok(Value::Null) => None,
            Ok(message) => match rustgroovy_runtime::to_text(self, message) {
                Ok(text) => Some(text.to_output()),
                Err(fault) => return self.diagnostic(*fault),
            },
            Err(fault) => return self.diagnostic(*fault),
        };
        Diagnostic::exception(class, message, span)
    }

    /// How much of the stack of this thread is in use.
    fn native_stack(&self) -> usize {
        self.stack_start.abs_diff(address_of_stack())
    }

    /// Makes room for the registers of a method.
    fn enter(&mut self, slots: usize) {
        self.base = self.stack.len();
        self.stack.resize(self.base + slots, Value::Null);
    }

    /// Collects garbage if it is worth it. Every value that is still in use
    /// must be on the stack, in a variable or kept.
    fn safepoint(&mut self) {
        let java = self.state.java.as_deref();
        if self.state.heap.should_collect() || java.is_some_and(Jvm::should_collect) {
            let unsent = java.map_or_else(Vec::new, |java| java.roots(&self.state.heap));
            let globals = self.state.globals.iter().flatten();
            let roots = self.stack.iter().chain(&self.state.constants);
            let statics = self.state.statics.iter().flatten().flatten();
            let records = self.records.iter().map(|(_, value)| value);
            let faults = self
                .faults
                .iter()
                .flatten()
                .filter_map(|fault| match **fault {
                    Fault::Thrown(ref value, _) => Some(value),
                    _ => None,
                });
            let roots = roots
                .chain(globals)
                .chain(&self.kept)
                .chain(statics)
                .chain(records)
                .chain(faults)
                .chain(&unsent)
                .copied()
                .chain(self.state.meta.values());
            self.state.heap.collect(roots);
            if let Some(java) = java {
                java.release(&self.state.heap);
            }
        }
    }
}

impl Host for Interpreter<'_> {
    fn heap(&self) -> &Heap {
        &self.state.heap
    }

    fn heap_mut(&mut self) -> &mut Heap {
        &mut self.state.heap
    }

    fn call(&mut self, closure: Value, args: &[Value]) -> rustgroovy_runtime::Result<Value> {
        self.with_args(args, |this, start| {
            this.call_closure(closure, start, "doCall")
        })
    }

    fn invoke(
        &mut self,
        receiver: Value,
        name: &str,
        args: &[Value],
    ) -> rustgroovy_runtime::Result<Value> {
        self.with_args(args, |this, start| this.call_value(receiver, name, start))
    }

    fn construct(&mut self, class: Class, args: &[Value]) -> Result<Value> {
        self.with_args(args, |this, start| this.construct(class, start, None, None))
    }

    fn copy_java(&mut self, collection: Value) -> Result<Value> {
        self.copy_collection(collection)
    }

    fn property(&mut self, receiver: Value, name: &str) -> rustgroovy_runtime::Result<Value> {
        self.read_property(receiver, name)
    }

    fn properties(&mut self, object: Value) -> Result<Vec<(String, Value)>> {
        self.list_properties(object)
    }

    fn is_subclass(&self, class: Class, above: Class) -> Result<bool> {
        if class.extends(above) {
            return Ok(true);
        }
        let Some(java) = &self.state.java else {
            return Ok(false);
        };
        match (class.element(), above.element()) {
            (Some(item), Some(above)) if !item.is_primitive() && !above.is_primitive() => {
                self.is_subclass(item, above)
            }
            _ if above.is_java() => java.is_only_there(above, class),
            _ => Ok(false),
        }
    }

    fn keep(&mut self, value: Value) {
        if let Value::Object(_) = value {
            self.kept.push(value);
        }
    }

    fn kept(&self) -> usize {
        self.kept.len()
    }

    fn release(&mut self, count: usize) {
        self.kept.truncate(count);
    }

    fn check_stack(&self) -> rustgroovy_runtime::Result<()> {
        if self.native_stack() + self.frames * FRAME > self.options.stack {
            return Err(Fault::bare("java.lang.StackOverflowError"));
        }
        Ok(())
    }

    fn print(&mut self, text: &str) {
        // Java ignores errors when printing as well.
        let _ = self.out.write_all(text.as_bytes());
    }

    fn script_class(&self) -> &str {
        &self.options.class
    }

    fn closure_class(&self, index: usize) -> String {
        self.program.closures[index].class.clone()
    }

    fn closure_params(&self, index: usize) -> Vec<Class> {
        let params = &self.program.closures[index].function.params;
        params.iter().map(|param| param.class).collect()
    }
}

const LINE_END: &str = if cfg!(windows) { "\r\n" } else { "\n" };

/// What a variable or method without a value gives.
fn default_value(class: Class) -> Value {
    match class {
        Class::PrimitiveBoolean => Value::Boolean(false),
        Class::PrimitiveChar => Value::Character(0),
        Class::PrimitiveByte => Value::Byte(0),
        Class::PrimitiveShort => Value::Short(0),
        Class::PrimitiveInt => Value::Integer(0),
        Class::PrimitiveLong => Value::Long(0),
        Class::PrimitiveFloat => Value::Float(0.0),
        Class::PrimitiveDouble => Value::Double(0.0),
        _ => Value::Null,
    }
}
