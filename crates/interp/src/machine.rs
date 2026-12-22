//! Runs the code of [`bytecode`](crate::bytecode).

use rustgroovy_diagnostics::Span;
use rustgroovy_runtime::{
    Class, Cursor, Fault, Host, Object, Operator, RangeItems, Value, cast, integer, is_case,
    is_true, long, step, to_text,
};
use rustgroovy_sema::hir::{Body, Catch, Comparison, Returns, Variable};

use crate::bytecode::{Code, Op, Register, compile};
use crate::exec::is_unsupported;
use crate::{FRAME, Interpreter, Result, at, default_value};

/// Where to go on after a call.
struct Caller<'a> {
    code: &'a Code<'a>,
    pc: usize,
    base: usize,
    /// What the method that was called returns, and the register for it.
    returns: Returns,
    dst: Register,
}

/// Where to go on after a fault, and what was running there.
struct Handler<'a> {
    code: &'a Code<'a>,
    to: usize,
    base: usize,
    callers: usize,
    items: usize,
    faults: usize,
}

/// The items that a `for` loop goes through.
enum Items {
    Value(Cursor),
    Range(RangeItems),
}

/// What is going on in code and the methods that it called.
#[derive(Default)]
struct Run<'a> {
    callers: Vec<Caller<'a>>,
    handlers: Vec<Handler<'a>>,
    items: Vec<Items>,
}

impl<'a> Interpreter<'a> {
    pub(crate) fn code_of(&self, body: &'a Body) -> Result<&'a Code<'a>> {
        let compile = || compile(self.program, &self.state.constants, body);
        let code = self.codes[body.number].get_or_init(compile).as_ref();
        code.ok_or_else(|| Fault::unsupported("code with this many variables"))
    }

    /// Runs bytecode whose registers are on top of the stack. Returns its value
    /// and the place where that was computed, or `None` without `return`.
    pub(crate) fn run_code(&mut self, code: &'a Code<'a>) -> Result<Option<(Value, Span)>> {
        if let Some(expr) = code.only {
            return Ok(Some((self.eval(expr)?, expr.span)));
        }
        let (kept, faults) = (self.kept.len(), self.faults.len());
        let mut run = Run::default();
        let (mut code, mut pc) = (code, 0);
        loop {
            match self.execute(&mut run, code, pc, kept) {
                Ok(value) => return Ok(value),
                Err(fault) => (code, pc) = self.handle(fault, &mut run, faults)?,
            }
            self.kept.truncate(kept);
        }
    }

    /// Makes a fault pending in the code that handles it, and returns where that
    /// starts. `faults` is how many were pending before the run.
    #[cold]
    fn handle(
        &mut self,
        fault: Box<Fault>,
        run: &mut Run<'a>,
        faults: usize,
    ) -> Result<(&'a Code<'a>, usize)> {
        let handler = match is_unsupported(&fault) {
            true => None,
            false => run.handlers.pop(),
        };
        let Some(handler) = handler else {
            self.frames -= run.callers.len();
            self.faults.truncate(faults);
            return Err(fault);
        };
        self.frames -= run.callers.len() - handler.callers;
        run.callers.truncate(handler.callers);
        run.items.truncate(handler.items);
        self.faults.truncate(handler.faults);
        self.faults.push(Some(fault));
        self.base = handler.base;
        let registers = self.base + handler.code.registers;
        self.stack.resize(registers, Value::Null);
        Ok((handler.code, handler.to))
    }

    #[inline(never)]
    fn execute(
        &mut self,
        run: &mut Run<'a>,
        mut code: &'a Code<'a>,
        mut pc: usize,
        kept: usize,
    ) -> Result<Option<(Value, Span)>> {
        // Found out at the first call, as most code makes none.
        let mut max_frames = 0;
        let mut base = self.base;

        macro_rules! register {
            ($register:expr) => {
                self.stack[base + usize::from($register)]
            };
        }
        macro_rules! check {
            ($result:expr) => {
                $result.map_err(at(code.spans[pc - 1]))?
            };
        }
        // The stack may be longer than the registers after a call.
        macro_rules! reserve {
            () => {
                if self.stack.len() < base + code.registers {
                    self.stack.resize(base + code.registers, Value::Null);
                }
            };
        }
        // Forgets what the tree walker or the library left.
        macro_rules! clean {
            () => {
                self.stack.truncate(base + code.registers);
                self.kept.truncate(kept);
            };
        }
        // Whole numbers are written as such: a value that was put together
        // elsewhere is slow to read right after it was written.
        macro_rules! operate {
            ($op:expr, $left:expr, $right:expr, [$($dst:expr),+], |$value:ident| $else:expr) => {
                match ($left, $right) {
                    (Value::Integer(x), Value::Integer(y)) if let Some(n) = integer($op, x, y) => {
                        $(register!($dst) = Value::Integer(n);)+
                    }
                    (Value::Long(x), Value::Integer(y))
                        if let Some(n) = long($op, x, y.into()) =>
                    {
                        $(register!($dst) = Value::Long(n);)+
                    }
                    (Value::Long(x), Value::Long(y)) if let Some(n) = long($op, x, y) => {
                        $(register!($dst) = Value::Long(n);)+
                    }
                    (left, right) => {
                        let $value = self.operate_at($op, left, right, code.spans[pc - 1])?;
                        $else;
                    }
                }
            };
        }
        macro_rules! leave {
            ($value:expr) => {{
                let value = $value;
                let Some(caller) = run.callers.pop() else {
                    return Ok(value);
                };
                self.frames -= 1;
                let value = self.returned(caller.returns, value)?;
                (code, pc, base) = (caller.code, caller.pc, caller.base);
                self.base = base;
                reserve!();
                register!(caller.dst) = value;
            }};
        }

        loop {
            let op = code.ops[pc];
            pc += 1;
            match op {
                Op::Load { dst, value } => register!(dst) = code.values[value as usize],
                Op::Move { dst, src } => register!(dst) = register!(src),
                Op::Operate {
                    op,
                    dst,
                    left,
                    right,
                } => {
                    let (left, right) = (register!(left), register!(right));
                    operate!(op, left, right, [dst], |value| register!(dst) = value);
                }
                Op::OperateInteger {
                    op,
                    dst,
                    left,
                    right,
                } => {
                    let (left, right) = (register!(left), Value::Integer(right));
                    operate!(op, left, right, [dst], |value| register!(dst) = value);
                }
                Op::Compare {
                    op,
                    primitive,
                    dst,
                    left,
                    right,
                } => {
                    let (left, right) = (register!(left), register!(right));
                    let span = code.spans[pc - 1];
                    register!(dst) = self.compare_at(op, left, right, primitive, span)?;
                }
                Op::JumpCompare {
                    op,
                    primitive,
                    when,
                    left,
                    right,
                    to,
                } => {
                    let (left, right) = (register!(left), register!(right));
                    let holds = match compare_integers(op, left, right) {
                        Some(holds) => holds,
                        None => {
                            let span = code.spans[pc - 1];
                            let result = self.compare_at(op, left, right, primitive, span)?;
                            result == Value::Boolean(true)
                        }
                    };
                    if holds == when {
                        pc = to as usize;
                    }
                }
                Op::JumpCompareInteger {
                    op,
                    primitive,
                    when,
                    left,
                    right,
                    to,
                } => {
                    let (left, right) = (register!(left), Value::Integer(right));
                    let holds = match compare_integers(op, left, right) {
                        Some(holds) => holds,
                        None => {
                            let span = code.spans[pc - 1];
                            let result = self.compare_at(op, left, right, primitive, span)?;
                            result == Value::Boolean(true)
                        }
                    };
                    if holds == when {
                        pc = to as usize;
                    }
                }
                Op::JumpIf { when, src, to } => {
                    let holds = match register!(src) {
                        Value::Boolean(value) => value,
                        value => check!(is_true(self, value)),
                    };
                    if holds == when {
                        pc = to as usize;
                    }
                }
                Op::Jump { to } => pc = to as usize,
                Op::Not { dst, src } => {
                    let value = register!(src);
                    let holds = check!(is_true(self, value));
                    register!(dst) = Value::Boolean(!holds);
                }
                Op::Store { slot, src, class } => {
                    let value = register!(src);
                    let class = code.classes[class as usize];
                    register!(slot) = check!(self.converted(value, class));
                }
                Op::Update {
                    op,
                    dst,
                    slot,
                    right,
                    class,
                } => {
                    let (old, right) = (register!(slot), register!(right));
                    // The variable accepts the class that it had before.
                    operate!(op, old, right, [slot, dst], |value| {
                        register!(dst) = value;
                        let class = code.classes[class as usize];
                        register!(slot) = check!(self.converted(value, class));
                    });
                }
                Op::Step {
                    increment,
                    prefix,
                    dst,
                    slot,
                    class,
                } => {
                    let old = register!(slot);
                    if let Value::Integer(n) = old {
                        let new = n.wrapping_add(if increment { 1 } else { -1 });
                        register!(slot) = Value::Integer(new);
                        register!(dst) = Value::Integer(if prefix { new } else { n });
                        continue;
                    }
                    let new = check!(step(self, old, increment));
                    register!(dst) = new;
                    let class = code.classes[class as usize];
                    register!(slot) = check!(self.converted(new, class));
                    if !prefix {
                        register!(dst) = old;
                    }
                }
                Op::Read { dst, variable } => {
                    let value = check!(self.read(code.variables[variable as usize]));
                    register!(dst) = value;
                }
                Op::Write { src, variable } => {
                    let value = register!(src);
                    check!(self.write(code.variables[variable as usize], value));
                }
                Op::Round => {
                    clean!();
                    self.safepoint();
                }
                Op::Call { site, dst, start } => {
                    let site = &code.sites[site as usize];
                    let from = base + usize::from(start);
                    if let Some(function) = site.direct
                        && self.closure == Value::Null
                        && self.class.is_none()
                        && let Ok(callee) = self.code_of(&function.body)
                        && let mut args = self.stack[from..].iter().zip(&function.params)
                        && args.all(|(value, param)| self.fits(*value, param.class))
                    {
                        if self.frames >= max_frames {
                            max_frames = self.max_frames();
                            if self.frames >= max_frames {
                                check!(Err(Fault::bare("java.lang.StackOverflowError")));
                            }
                        }
                        self.frames += 1;
                        run.callers.push(Caller {
                            code,
                            pc,
                            base,
                            returns: function.returns,
                            dst,
                        });
                        (code, pc, base) = (callee, 0, from);
                        self.base = base;
                        reserve!();
                        let locals = base + site.args.len()..base + function.body.slots;
                        self.stack[locals].fill(Value::Null);
                        self.safepoint();
                        continue;
                    }
                    let top = self.stack.len();
                    self.stack.extend_from_within(from..from + site.args.len());
                    let result = self.call_name(site.name, site.functions, site.args, top);
                    let value = check!(result);
                    clean!();
                    register!(dst) = value;
                }
                Op::Return { src } => {
                    leave!(Some((register!(src), code.spans[pc - 1])));
                }
                Op::End => leave!(None),
                Op::Eval { dst, expr } => {
                    let value = self.eval(code.exprs[expr as usize])?;
                    clean!();
                    register!(dst) = value;
                }
                Op::Items { src } => {
                    let value = register!(src);
                    let source = check!(self.start_items(&mut run.items, value));
                    clean!();
                    register!(src + 1) = source;
                }
                Op::RangeItems {
                    from,
                    exclude_from,
                    exclude_to,
                } => {
                    let (from, to) = (register!(from), register!(from + 1));
                    let exclude = (exclude_from, exclude_to);
                    check!(self.start_range(&mut run.items, from, to, exclude));
                    clean!();
                }
                Op::Next { round, to } => {
                    let item = match run.items.last_mut().expect("a loop has items") {
                        Items::Value(cursor) => cursor.next(self),
                        Items::Range(range) => range.next(self),
                    };
                    let Some(item) = check!(item) else {
                        pc = to as usize;
                        continue;
                    };
                    let round = &code.rounds[round as usize];
                    // The next item of a range is computed from this one.
                    register!(round.item) = item;
                    let item = check!(self.converted(item, round.class));
                    self.declare(round.slot, round.shared, item);
                    clean!();
                    self.safepoint();
                }
                Op::EndItems => {
                    run.items.pop();
                }
                Op::JumpCase { value, subject, to } => {
                    let (value, subject) = (register!(value), register!(subject));
                    let matches = check!(is_case(self, value, subject));
                    clean!();
                    if matches {
                        pc = to as usize;
                    }
                }
                Op::Item { dst, src, index } => {
                    let value = register!(src);
                    let item = check!(self.item_of(value, index.into()));
                    clean!();
                    register!(dst) = item;
                }
                Op::Declare { src, variable } => {
                    let value = Some(register!(src));
                    check!(self.declare_variable(code.variables[variable as usize], value));
                }
                Op::Throw { src } => {
                    let value = register!(src);
                    if value == Value::Null {
                        let message = "Cannot throw exception because \"null\" is null";
                        check!(Err(Fault::null_pointer(message)));
                    }
                    return Err(Box::new(Fault::Thrown(value, code.spans[pc - 1])));
                }
                Op::Assert { statement } => {
                    self.assert(code.asserts[statement as usize])?;
                    clean!();
                }
                Op::Try { to } => run.handlers.push(Handler {
                    code,
                    to: to as usize,
                    base,
                    callers: run.callers.len(),
                    items: run.items.len(),
                    faults: self.faults.len(),
                }),
                Op::EndTry => {
                    run.handlers.pop();
                }
                Op::Catch { catches } => {
                    pc = self.catch(&code.catches[catches as usize])?;
                }
                Op::Finally => self.faults.push(None),
                Op::EndFinally => {
                    if let Some(fault) = self.faults.pop().flatten() {
                        return Err(fault);
                    }
                }
                Op::Forget => {
                    self.faults.pop();
                }
                Op::Close { variable } => {
                    check!(self.close(code.variables[variable as usize]));
                    clean!();
                }
            }
        }
    }

    // These are apart to keep the frame of `execute` small.

    /// Starts a `for` loop. Returns what must be kept besides the value.
    #[inline(never)]
    fn start_items(&mut self, items: &mut Vec<Items>, value: Value) -> Result<Value> {
        let cursor = if let Some(Object::GString(_)) = self.state.heap.object(value) {
            Cursor::of_text(to_text(self, value)?)
        } else {
            Cursor::new(self, value)?
        };
        // It can depend on an iterator that the value made.
        let source = cursor.source();
        items.push(Items::Value(cursor));
        Ok(source)
    }

    #[inline(never)]
    fn start_range(
        &mut self,
        items: &mut Vec<Items>,
        from: Value,
        to: Value,
        exclude: (bool, bool),
    ) -> Result<()> {
        items.push(Items::Range(RangeItems::new(self, from, to, exclude)?));
        Ok(())
    }

    /// Gives the pending fault to the first `catch` block that handles it.
    /// Returns where that starts.
    #[inline(never)]
    fn catch(&mut self, catches: &[(&Catch, usize)]) -> Result<usize> {
        let fault = self.faults.pop().flatten().expect("a fault is pending");
        let value = self.exception(&fault)?;
        let class = value.class(&self.state.heap).unwrap_or(Class::Object);
        let handles = |catch: &Catch| catch.classes.iter().any(|caught| class.extends(*caught));
        let Some((catch, to)) = catches.iter().find(|(catch, _)| handles(catch)) else {
            return Err(fault);
        };
        self.declare(catch.slot, catch.shared, value);
        Ok(*to)
    }

    /// Closes the resource of a `try`.
    #[inline(never)]
    fn close(&mut self, variable: Variable) -> Result<()> {
        let resource = self.read(variable)?;
        if resource == Value::Null {
            return Ok(());
        }
        match self.invoke(resource, "close", &[]) {
            // Java adds the exception of `close` to the other one.
            Err(fault) if !is_unsupported(&fault) && !matches!(self.faults.last(), Some(None)) => {
                Ok(())
            }
            result => result.map(drop),
        }
    }

    /// An item of the value of `(a, b) = value`.
    #[inline(never)]
    fn item_of(&mut self, value: Value, index: usize) -> Result<Value> {
        let heap = &self.state.heap;
        if value.is(heap, Class::Map) || value.is(heap, Class::Set) {
            return self.refuse("multiple assignment from this value");
        }
        match heap.object(value) {
            Some(Object::Array(array)) if index >= array.items.len() => Ok(Value::Null),
            _ => self.get_index(value, Value::Integer(index as i32)),
        }
    }

    /// How many calls inside of bytecode fit in the stack that is left.
    fn max_frames(&self) -> usize {
        self.options.stack.saturating_sub(self.native_stack()) / FRAME
    }

    /// Whether converting a value to a class returns the value itself.
    #[inline(always)]
    fn fits(&self, value: Value, class: Class) -> bool {
        match (value, class) {
            (_, Class::Object)
            | (Value::Integer(_), Class::PrimitiveInt)
            | (Value::Long(_), Class::PrimitiveLong)
            | (Value::Double(_), Class::PrimitiveDouble)
            | (Value::Boolean(_), Class::PrimitiveBoolean) => true,
            _ => {
                let from = value.class(&self.state.heap);
                from.is_some_and(|from| from.extends(class.boxed()))
            }
        }
    }

    /// Converts a value to the class of a variable.
    #[inline(always)]
    fn converted(&mut self, value: Value, class: Class) -> Result<Value> {
        match self.fits(value, class) {
            true => Ok(value),
            false => cast(self, value, class),
        }
    }

    // The tree walker has `compare` and `operate` inlined, and gets slower if they
    // are not. So there is one more copy of each for the machine.
    #[inline(never)]
    fn compare_at(
        &mut self,
        op: Comparison,
        left: Value,
        right: Value,
        primitive: bool,
        span: Span,
    ) -> Result<Value> {
        self.compare(op, left, right, primitive, span)
    }

    #[inline(never)]
    fn operate_at(&mut self, op: Operator, left: Value, right: Value, span: Span) -> Result<Value> {
        self.operate(op, left, right).map_err(at(span))
    }

    /// What a method returns for the value of its code.
    #[inline(always)]
    pub(crate) fn returned(
        &mut self,
        returns: Returns,
        value: Option<(Value, Span)>,
    ) -> Result<Value> {
        match (returns, value) {
            (Returns::Void, _) => Ok(Value::Null),
            (Returns::Value(class), Some((value, span))) => {
                self.converted(value, class).map_err(at(span))
            }
            (Returns::Value(class), None) => Ok(default_value(class)),
        }
    }
}

/// Compares two values if both are `Integer`.
#[inline(always)]
fn compare_integers(op: Comparison, left: Value, right: Value) -> Option<bool> {
    let (Value::Integer(left), Value::Integer(right)) = (left, right) else {
        return None;
    };
    Some(match op {
        Comparison::Equal => left == right,
        Comparison::NotEqual => left != right,
        Comparison::Less => left < right,
        Comparison::LessEqual => left <= right,
        Comparison::Greater => left > right,
        Comparison::GreaterEqual => left >= right,
        Comparison::Order => return None,
    })
}
