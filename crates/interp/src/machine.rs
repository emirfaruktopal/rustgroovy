//! Runs the code of [`bytecode`](crate::bytecode).

use rustgroovy_diagnostics::Span;
use rustgroovy_runtime::{Class, Fault, Operator, Value, cast, integer, is_true, long, step};
use rustgroovy_sema::hir::{Body, Comparison, Returns, Stmt};

use crate::bytecode::{Code, Op, Register, compile};
use crate::exec::Flow;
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

impl<'a> Interpreter<'a> {
    /// The code of a body, or `None` if it has to run through the tree.
    pub(crate) fn code_of(&self, body: &'a Body) -> Option<&'a Code<'a>> {
        // The variables of a session outlive its code.
        if self.program.kept.is_some() {
            return None;
        }
        let compile = || compile(self.program, &self.state.constants, body);
        self.codes[body.number].get_or_init(compile).as_ref()
    }

    /// Runs bytecode whose registers are on top of the stack. Returns its value
    /// and the place where that was computed, or `None` without `return`.
    pub(crate) fn run_code(&mut self, code: &'a Code<'a>) -> Result<Option<(Value, Span)>> {
        let mut callers = Vec::new();
        let result = self.execute(code, &mut callers);
        // Those that a fault left.
        self.frames -= callers.len();
        result
    }

    /// Runs a body in a frame of its own size, see `code_of`.
    pub(crate) fn run_either(
        &mut self,
        code: Option<&'a Code<'a>>,
        body: &'a Body,
    ) -> Result<Option<(Value, Span)>> {
        match code {
            Some(code) => self.run_code(code),
            None => self.body(&body.statements),
        }
    }

    #[inline(never)]
    fn execute(
        &mut self,
        mut code: &'a Code<'a>,
        callers: &mut Vec<Caller<'a>>,
    ) -> Result<Option<(Value, Span)>> {
        let kept = self.kept.len();
        // Found out at the first call, as most code makes none.
        let mut max_frames = 0;
        let mut base = self.base;
        let mut pc = 0;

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
                let Some(caller) = callers.pop() else {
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
                        && let Some(callee) = self.code_of(&function.body)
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
                        callers.push(Caller {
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
                Op::Run { statement } => {
                    let statement = &code.statements[statement as usize];
                    let flow = self.run_statement(statement.tree)?;
                    clean!();
                    let around = |level| statement.loops[statement.loops.len() - 1 - level];
                    match flow {
                        Flow::Next => {}
                        Flow::Break(level) => pc = around(level).0,
                        Flow::Continue(level) => pc = around(level).1,
                        Flow::Return(value, span) => {
                            // Converting it can run code of the script.
                            self.stack.push(value);
                            leave!(Some((value, span)));
                        }
                    }
                }
            }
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

    // The tree walker has `compare`, `statement` and `operate` inlined, and gets
    // slower if they are not. So there is one more copy of each for the machine.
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
    fn run_statement(&mut self, statement: &Stmt) -> Result<Flow> {
        self.statement(statement)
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
