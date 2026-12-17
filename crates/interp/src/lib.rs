//! Runs resolved scripts by walking their tree.

mod eval;
mod exec;
mod range;

use std::io::Write;

use rustgroovy_ast::Literal;
use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_runtime::{
    BigDecimal, Choice, Class, Fault, Heap, Signature, Value, cast, cast_argument, choose,
    missing_function, script_accepts_call,
};
use rustgroovy_sema::hir::{self, Expr, ExprKind};

type Result<T> = std::result::Result<T, Box<Diagnostic>>;

/// How to run a script.
#[derive(Debug, Clone)]
pub struct Options {
    /// The name of the script's class, which error messages mention.
    pub class: String,
    /// Bytes of stack that the script may use. The thread needs more than this.
    pub stack: usize,
    /// Collects garbage as often as possible, to find mistakes.
    pub always_collect: bool,
}

/// Runs a script that prints to `out`.
pub fn run(
    program: &hir::Program,
    options: &Options,
    out: &mut dyn Write,
) -> std::result::Result<(), Diagnostic> {
    let mut heap = Heap::new();
    if options.always_collect {
        heap.always_collect();
    }
    let constants = program
        .constants
        .iter()
        .map(|literal| constant(&mut heap, literal))
        .collect();
    let mut interpreter = Interpreter {
        program,
        options,
        out,
        heap,
        constants,
        globals: vec![None; program.globals.len()],
        stack: Vec::new(),
        base: 0,
        stack_start: address_of_stack(),
    };
    interpreter.enter(program.main.slots);
    interpreter
        .body(&program.main.statements)
        .map(drop)
        .map_err(|fault| *fault)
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
    options: &'a Options,
    out: &'a mut dyn Write,
    heap: Heap,
    constants: Vec<Value>,
    /// `None` until a variable is assigned.
    globals: Vec<Option<Value>>,
    /// The local variables of all running methods, each followed by values
    /// that are in use while something else is evaluated.
    stack: Vec<Value>,
    /// Where the local variables of the current method start.
    base: usize,
    stack_start: usize,
}

/// Adds the place to a fault.
fn at(span: Span) -> impl Fn(Box<Fault>) -> Box<Diagnostic> {
    move |fault| {
        Box::new(match *fault {
            Fault::Exception { class, message } => Diagnostic::exception(class, message, span),
            Fault::Unsupported(feature) => Diagnostic::unsupported(feature, span),
        })
    }
}

impl<'a> Interpreter<'a> {
    /// Makes room for the local variables of a method.
    fn enter(&mut self, slots: usize) {
        self.base = self.stack.len();
        self.stack.resize(self.base + slots, Value::Null);
    }

    /// Collects garbage if it is worth it. Every value that is still in use
    /// must be on the stack or in a variable.
    fn safepoint(&mut self) {
        if self.heap.should_collect() {
            let globals = self.globals.iter().flatten();
            let roots = self.stack.iter().chain(&self.constants).chain(globals);
            self.heap.collect(roots.copied());
        }
    }

    /// Calls `name(args)`. The arguments are on top of the stack, which this
    /// leaves in an unspecified state.
    fn call(
        &mut self,
        name: &str,
        functions: &[usize],
        arg_exprs: &[Expr],
        span: Span,
    ) -> Result<Value> {
        let program = self.program;
        let args = arg_exprs.len();
        let args_start = self.stack.len() - args;
        if functions.is_empty() {
            return self.built_in(name, args_start, span);
        }

        // Most methods are not overloaded and accept anything.
        let mut choice = None;
        if let [index] = functions
            && let [params] = &program.functions[*index].overloads[..]
            && params.len() == args
            && program.functions[*index]
                .params
                .iter()
                .all(|param| param.class == Class::Object)
        {
            choice = Some((*index, &params[..]));
        }
        let (index, used) = match choice {
            Some(choice) => choice,
            None => {
                let overloads: Vec<(usize, &[usize])> = functions
                    .iter()
                    .flat_map(|&index| {
                        let overloads = program.functions[index].overloads.iter();
                        overloads.map(move |used| (index, &used[..]))
                    })
                    .collect();
                let params: Vec<Vec<Class>> = overloads
                    .iter()
                    .map(|(index, used)| {
                        let params = &program.functions[*index].params;
                        used.iter().map(|&param| params[param].class).collect()
                    })
                    .collect();
                let params: Vec<&[Class]> = params.iter().map(|params| &params[..]).collect();
                let mut classes = Vec::with_capacity(args);
                for (index, arg) in self.stack[args_start..].iter().enumerate() {
                    let class = arg.class(&self.heap);
                    let Some(cast) = cast_class(&arg_exprs[index]) else {
                        classes.push(class);
                        continue;
                    };
                    // Groovy looks for a method for the class of the cast.
                    let accepts = |class| {
                        params
                            .iter()
                            .any(|params| params.get(index) == Some(&class))
                    };
                    let decides = if cast.is_primitive() {
                        accepts(cast) && accepts(cast.boxed())
                    } else {
                        cast.is_abstract() && params.len() > 1
                    };
                    if decides {
                        let feature = "a cast that chooses between several methods";
                        return Err(Box::new(Diagnostic::unsupported(feature, span)));
                    }
                    classes.push(class.or(Some(cast).filter(|cast| !cast.is_abstract())));
                }
                match choose(&params, &classes) {
                    Choice::Method(index) => overloads[index],
                    Choice::None => return self.built_in(name, args_start, span),
                    Choice::Ambiguous => {
                        let feature = "calls that several methods accept equally well";
                        return Err(Box::new(Diagnostic::unsupported(feature, span)));
                    }
                }
            }
        };
        if script_accepts_call(&self.heap, name, &self.stack[args_start..]) {
            let feature = format!("overloading the built-in method {name}()");
            return Err(Box::new(Diagnostic::unsupported(feature, span)));
        }

        let here = address_of_stack();
        if self.stack_start.abs_diff(here) > self.options.stack {
            return Err(Box::new(Diagnostic::exception(
                "java.lang.StackOverflowError",
                None,
                span,
            )));
        }

        self.safepoint();
        let function = &program.functions[index];
        let caller = self.base;
        self.enter(function.body.slots);
        for (arg, &param) in used.iter().enumerate() {
            // A missing argument is null.
            let value = if arg < args {
                self.stack[args_start + arg]
            } else {
                Value::Null
            };
            let class = function.params[param].class;
            let value = cast_argument(&mut self.heap, value, class).map_err(at(span))?;
            self.stack[self.base + param] = value;
        }
        for (index, param) in function.params.iter().enumerate() {
            if !used.contains(&index)
                && let Some(default) = &param.default
            {
                let value = self.eval(default)?;
                let value = cast(&mut self.heap, value, param.class).map_err(at(default.span))?;
                self.stack[self.base + index] = value;
            }
        }
        let returned = self.body(&function.body.statements)?;
        self.base = caller;
        match (function.returns, returned) {
            (hir::Returns::Void, _) => Ok(Value::Null),
            (hir::Returns::Value(class), Some((value, span))) => {
                cast(&mut self.heap, value, class).map_err(at(span))
            }
            (hir::Returns::Value(class), None) => Ok(default_value(class)),
        }
    }

    /// Calls a method that every script has.
    fn built_in(&mut self, name: &str, args_start: usize, span: Span) -> Result<Value> {
        let args = &self.stack[args_start..];
        match (name, args) {
            ("print" | "println", [_]) | ("println", []) => {
                let mut text = match args {
                    [value] => value.to_text(&self.heap).to_output(),
                    _ => String::new(),
                };
                if name == "println" {
                    text.push_str(LINE_END);
                }
                // Java ignores errors when printing as well.
                let _ = self.out.write_all(text.as_bytes());
                Ok(Value::Null)
            }
            _ => {
                let own: Vec<_> = self.program.functions.iter().flat_map(signatures).collect();
                let class = &self.options.class;
                Err(at(span)(missing_function(
                    &self.heap, class, &own, name, args,
                )))
            }
        }
    }
}

const LINE_END: &str = if cfg!(windows) { "\r\n" } else { "\n" };

/// The signatures of a method and of the variants with fewer parameters.
fn signatures(function: &hir::Function) -> impl Iterator<Item = Signature<'_>> {
    function.overloads.iter().map(|used| Signature {
        name: &function.name,
        params: used
            .iter()
            .map(|&param| function.params[param].class.name())
            .collect(),
    })
}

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

/// The class of an argument that is written as a cast.
fn cast_class(arg: &Expr) -> Option<Class> {
    match &arg.kind {
        ExprKind::Cast(class, _) | ExprKind::As(class, _) => Some(*class),
        _ => None,
    }
}
