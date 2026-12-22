//! Code for the register machine, and the compiler that makes it from the tree.
//!
//! The registers of a method are its local variables, followed by temporary
//! values. What the compiler does not know stays a piece of the tree, which the
//! machine hands to the tree walker.

use rustgroovy_diagnostics::Span;
use rustgroovy_runtime::{Class, Operator, Value, script_has_method};
use rustgroovy_sema::hir::{self, Comparison, Expr, ExprKind, Stmt, Variable};

use crate::default_value;

pub(crate) type Register = u16;

/// An instruction. `to` is the index of another one.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Op {
    Load {
        dst: Register,
        value: u32,
    },
    Move {
        dst: Register,
        src: Register,
    },
    Operate {
        op: Operator,
        dst: Register,
        left: Register,
        right: Register,
    },
    /// `left op right` with a literal.
    OperateInteger {
        op: Operator,
        dst: Register,
        left: Register,
        right: i32,
    },
    Compare {
        op: Comparison,
        primitive: bool,
        dst: Register,
        left: Register,
        right: Register,
    },
    /// Jumps if the comparison is `when`.
    JumpCompare {
        op: Comparison,
        primitive: bool,
        when: bool,
        left: Register,
        right: Register,
        to: u32,
    },
    JumpCompareInteger {
        op: Comparison,
        primitive: bool,
        when: bool,
        left: Register,
        right: i32,
        to: u32,
    },
    /// Jumps if the value is `when` as a condition.
    JumpIf {
        when: bool,
        src: Register,
        to: u32,
    },
    Jump {
        to: u32,
    },
    Not {
        dst: Register,
        src: Register,
    },
    /// Converts a value to the class of a variable and writes it there.
    Store {
        slot: Register,
        src: Register,
        class: u32,
    },
    /// `slot op= right`. `dst` gets the value before its conversion.
    Update {
        op: Operator,
        dst: Register,
        slot: Register,
        right: Register,
        class: u32,
    },
    Step {
        increment: bool,
        prefix: bool,
        dst: Register,
        slot: Register,
        class: u32,
    },
    /// Reads a variable that has no register of its own.
    Read {
        dst: Register,
        variable: u32,
    },
    Write {
        src: Register,
        variable: u32,
    },
    /// The start of a round of a loop.
    Round,
    /// The arguments are in the registers from `start` on.
    Call {
        site: u32,
        dst: Register,
        start: Register,
    },
    Return {
        src: Register,
    },
    /// The end of code without `return`.
    End,
    /// Evaluates a piece of the tree.
    Eval {
        dst: Register,
        expr: u32,
    },
    /// Runs a piece of the tree.
    Run {
        statement: u32,
    },
}

/// A call without a receiver.
pub(crate) struct Site<'a> {
    pub(crate) name: &'a str,
    pub(crate) functions: &'a [usize],
    pub(crate) args: &'a [Expr],
    /// The only method that can be meant, if the registers of the arguments can
    /// become its parameters.
    pub(crate) direct: Option<&'a hir::Function>,
}

/// A statement that runs through the tree.
pub(crate) struct Statement<'a> {
    pub(crate) tree: &'a Stmt,
    /// Where `break` and `continue` go in the loops around it, the closest last.
    pub(crate) loops: Vec<(usize, usize)>,
}

/// The code of a method, closure or initializer.
#[derive(Default)]
pub(crate) struct Code<'a> {
    pub(crate) ops: Vec<Op>,
    /// The place in the script of each instruction.
    pub(crate) spans: Vec<Span>,
    pub(crate) registers: usize,
    pub(crate) values: Vec<Value>,
    pub(crate) classes: Vec<Class>,
    pub(crate) variables: Vec<Variable>,
    pub(crate) sites: Vec<Site<'a>>,
    pub(crate) exprs: Vec<&'a Expr>,
    pub(crate) statements: Vec<Statement<'a>>,
}

/// Compiles a body. Returns `None` if it needs too many registers, or if the
/// machine would only hand pieces to the tree walker.
pub(crate) fn compile<'a>(
    program: &'a hir::Program,
    constants: &[Value],
    body: &'a hir::Body,
) -> Option<Code<'a>> {
    let mut compiler = Compiler {
        program,
        constants,
        code: Code {
            registers: body.slots,
            ..Code::default()
        },
        free: body.slots,
        labels: Vec::new(),
        loops: Vec::new(),
    };
    compiler.block(&body.statements);
    compiler.emit(Op::End, NOWHERE);
    let Compiler {
        mut code, labels, ..
    } = compiler;
    let is_tree = |op: &Op| {
        use Op::{End, Eval, Load, Return, Run};
        matches!(
            op,
            Load { .. } | Return { .. } | End | Eval { .. } | Run { .. }
        )
    };
    if code.registers > usize::from(Register::MAX) || code.ops.iter().all(is_tree) {
        return None;
    }
    for op in &mut code.ops {
        if let Op::Jump { to }
        | Op::JumpIf { to, .. }
        | Op::JumpCompare { to, .. }
        | Op::JumpCompareInteger { to, .. } = op
        {
            *to = labels[*to as usize] as u32;
        }
    }
    for statement in &mut code.statements {
        for (end, next) in &mut statement.loops {
            (*end, *next) = (labels[*end], labels[*next]);
        }
    }
    Some(code)
}

/// For instructions that cannot fail.
const NOWHERE: Span = Span { start: 0, end: 0 };

/// A place in the code that may not be known yet.
type Label = usize;

struct Compiler<'a, 'c> {
    program: &'a hir::Program,
    constants: &'c [Value],
    code: Code<'a>,
    /// The first register that is not in use.
    free: usize,
    labels: Vec<usize>,
    /// Where `break` and `continue` go, the closest loop last.
    loops: Vec<(Label, Label)>,
}

impl<'a> Compiler<'a, '_> {
    fn emit(&mut self, op: Op, span: Span) {
        self.code.ops.push(op);
        self.code.spans.push(span);
    }

    fn temporary(&mut self) -> Register {
        let register = self.free as Register;
        self.free += 1;
        self.code.registers = self.code.registers.max(self.free);
        register
    }

    fn label(&mut self) -> Label {
        self.labels.push(0);
        self.labels.len() - 1
    }

    /// Puts a label at the next instruction.
    fn place(&mut self, label: Label) {
        self.labels[label] = self.code.ops.len();
    }

    fn jump(&mut self, label: Label) {
        self.emit(Op::Jump { to: label as u32 }, NOWHERE);
    }

    fn class(&mut self, class: Class) -> u32 {
        let classes = &mut self.code.classes;
        let known = classes.iter().position(|known| *known == class);
        known.unwrap_or_else(|| {
            classes.push(class);
            classes.len() - 1
        }) as u32
    }

    fn load(&mut self, value: Value, dst: Register) {
        self.code.values.push(value);
        let value = self.code.values.len() as u32 - 1;
        self.emit(Op::Load { dst, value }, NOWHERE);
    }

    fn literal(&self, expr: &Expr) -> Option<Value> {
        Some(match expr.kind {
            ExprKind::Null => Value::Null,
            ExprKind::Boolean(value) => Value::Boolean(value),
            ExprKind::Integer(value) => Value::Integer(value),
            ExprKind::Long(value) => Value::Long(value),
            ExprKind::Float(value) => Value::Float(value),
            ExprKind::Double(value) => Value::Double(value),
            ExprKind::Constant(index) => self.constants[index],
            ExprKind::Class(class) => Value::Class(class),
            _ => return None,
        })
    }

    /// Evaluates an expression and returns the register with its value, which
    /// is that of a variable if it only reads one.
    fn value(&mut self, expr: &'a Expr) -> Register {
        if let ExprKind::Read(Variable::Local(slot, _)) = expr.kind {
            return slot as Register;
        }
        let dst = self.temporary();
        self.value_in(expr, dst);
        dst
    }

    /// Like `value`, for an operand that must stay the same while `next` runs.
    fn operand(&mut self, expr: &'a Expr, next: &Expr) -> Register {
        if !changes_locals(next) {
            return self.value(expr);
        }
        let dst = self.temporary();
        self.value_in(expr, dst);
        dst
    }

    /// Evaluates an expression into a temporary register.
    fn value_in(&mut self, expr: &'a Expr, dst: Register) {
        let span = expr.span;
        let free = self.free;
        match &expr.kind {
            _ if let Some(value) = self.literal(expr) => self.load(value, dst),
            ExprKind::Read(Variable::Local(slot, _)) => {
                let src = *slot as Register;
                self.emit(Op::Move { dst, src }, span);
            }
            ExprKind::Read(variable) => self.read(*variable, dst, span),
            ExprKind::Operate(op, left, right) => {
                let (op, left) = (*op, self.operand(left, right));
                let op = if let ExprKind::Integer(right) = right.kind {
                    Op::OperateInteger {
                        op,
                        dst,
                        left,
                        right,
                    }
                } else {
                    let right = self.value(right);
                    Op::Operate {
                        op,
                        dst,
                        left,
                        right,
                    }
                };
                self.emit(op, span);
            }
            &ExprKind::Compare {
                op,
                ref left,
                ref right,
                primitive,
            } => {
                let left = self.operand(left, right);
                let right = self.value(right);
                let op = Op::Compare {
                    op,
                    primitive,
                    dst,
                    left,
                    right,
                };
                self.emit(op, span);
            }
            ExprKind::Not(value) => {
                let src = self.value(value);
                self.emit(Op::Not { dst, src }, value.span);
            }
            ExprKind::And(..) | ExprKind::Or(..) => {
                let (no, end) = (self.label(), self.label());
                self.branch(expr, false, no);
                self.load(Value::Boolean(true), dst);
                self.jump(end);
                self.place(no);
                self.load(Value::Boolean(false), dst);
                self.place(end);
            }
            ExprKind::Ternary(condition, then, otherwise) => {
                let (no, end) = (self.label(), self.label());
                self.branch(condition, false, no);
                self.value_in(then, dst);
                self.jump(end);
                self.place(no);
                self.value_in(otherwise, dst);
                self.place(end);
            }
            ExprKind::Assign(Variable::Local(slot, class), value) => {
                self.value_in(value, dst);
                self.store(*slot, *class, dst, span);
            }
            ExprKind::Assign(variable, value) => {
                self.value_in(value, dst);
                self.write(*variable, dst, span);
            }
            ExprKind::Declare(Variable::Local(slot, class), value) => {
                match value {
                    Some(value) => {
                        self.value_in(value, dst);
                        self.store(*slot, *class, dst, span);
                    }
                    None => self.load(default_value(*class), *slot as Register),
                }
                let src = *slot as Register;
                self.emit(Op::Move { dst, src }, span);
            }
            ExprKind::Update(Variable::Local(slot, class), op, value) => {
                let (op, slot) = (*op, *slot);
                if changes_locals(value) {
                    let left = self.temporary();
                    let src = slot as Register;
                    self.emit(Op::Move { dst: left, src }, span);
                    let right = self.value(value);
                    let op = Op::Operate {
                        op,
                        dst,
                        left,
                        right,
                    };
                    self.emit(op, span);
                    self.store(slot, *class, dst, span);
                } else {
                    let op = Op::Update {
                        op,
                        dst,
                        slot: slot as Register,
                        right: self.value(value),
                        class: self.class(*class),
                    };
                    self.emit(op, span);
                }
            }
            ExprKind::Update(variable, op, value) => {
                let left = self.temporary();
                self.read(*variable, left, span);
                let right = self.value(value);
                let op = Op::Operate {
                    op: *op,
                    dst,
                    left,
                    right,
                };
                self.emit(op, span);
                self.write(*variable, dst, span);
            }
            ExprKind::Step {
                variable: Variable::Local(slot, class),
                prefix,
                increment,
            } => {
                let op = Op::Step {
                    increment: *increment,
                    prefix: *prefix,
                    dst,
                    slot: *slot as Register,
                    class: self.class(*class),
                };
                self.emit(op, span);
            }
            ExprKind::Step {
                variable,
                prefix,
                increment,
            } => {
                let slot = self.temporary();
                self.read(*variable, slot, span);
                let op = Op::Step {
                    increment: *increment,
                    prefix: *prefix,
                    dst,
                    slot,
                    class: self.class(Class::Object),
                };
                self.emit(op, span);
                self.write(*variable, slot, span);
            }
            ExprKind::Call {
                name,
                functions,
                args,
            } if !args.iter().any(|a| matches!(a.kind, ExprKind::Spread(_))) => {
                let start = self.free as Register;
                for arg in args {
                    let register = self.temporary();
                    self.value_in(arg, register);
                }
                self.code.sites.push(Site {
                    name,
                    functions,
                    args,
                    direct: self.direct(name, functions, args.len()),
                });
                let site = self.code.sites.len() as u32 - 1;
                self.emit(Op::Call { site, dst, start }, span);
            }
            _ => {
                self.code.exprs.push(expr);
                let expr = self.code.exprs.len() as u32 - 1;
                self.emit(Op::Eval { dst, expr }, span);
            }
        }
        self.free = free;
    }

    fn store(&mut self, slot: usize, class: Class, src: Register, span: Span) {
        let op = Op::Store {
            slot: slot as Register,
            src,
            class: self.class(class),
        };
        self.emit(op, span);
    }

    fn variable(&mut self, variable: Variable) -> u32 {
        self.code.variables.push(variable);
        self.code.variables.len() as u32 - 1
    }

    fn read(&mut self, variable: Variable, dst: Register, span: Span) {
        let variable = self.variable(variable);
        self.emit(Op::Read { dst, variable }, span);
    }

    fn write(&mut self, variable: Variable, src: Register, span: Span) {
        let variable = self.variable(variable);
        self.emit(Op::Write { src, variable }, span);
    }

    fn direct(&self, name: &str, functions: &[usize], args: usize) -> Option<&'a hir::Function> {
        let &[index] = functions else {
            return None;
        };
        let function = &self.program.functions[index];
        let params = &function.params;
        let mut in_order = params.iter().enumerate();
        let fits = matches!(&function.overloads[..], [used] if used.len() == args)
            && params.len() == args
            && in_order.all(|(index, param)| param.slot == index && !param.shared)
            // The last arguments may have to become an array.
            && params.last().is_none_or(|param| param.class.element().is_none());
        (fits && !script_has_method(name)).then_some(function)
    }

    /// Goes to a label if a condition is `when`, and else to what follows.
    fn branch(&mut self, expr: &'a Expr, when: bool, label: Label) {
        let span = expr.span;
        let free = self.free;
        let to = label as u32;
        match &expr.kind {
            &ExprKind::Compare {
                op,
                ref left,
                ref right,
                primitive,
            } if op != Comparison::Order => {
                let left = self.operand(left, right);
                let op = if let ExprKind::Integer(right) = right.kind {
                    Op::JumpCompareInteger {
                        op,
                        primitive,
                        when,
                        left,
                        right,
                        to,
                    }
                } else {
                    let right = self.value(right);
                    Op::JumpCompare {
                        op,
                        primitive,
                        when,
                        left,
                        right,
                        to,
                    }
                };
                self.emit(op, span);
            }
            ExprKind::Not(value) => self.branch(value, !when, label),
            ExprKind::And(left, right) | ExprKind::Or(left, right) => {
                // The value of the left side that decides alone.
                let decides = matches!(expr.kind, ExprKind::Or(..));
                if when == decides {
                    self.branch(left, when, label);
                    self.branch(right, when, label);
                } else {
                    let end = self.label();
                    self.branch(left, decides, end);
                    self.branch(right, when, label);
                    self.place(end);
                }
            }
            _ => {
                let src = self.value(expr);
                self.emit(Op::JumpIf { when, src, to }, span);
            }
        }
        self.free = free;
    }

    fn block(&mut self, statements: &'a [Stmt]) {
        for statement in statements {
            let free = self.free;
            self.statement(statement);
            self.free = free;
        }
    }

    fn statement(&mut self, statement: &'a Stmt) {
        match statement {
            Stmt::Expr(expr) => {
                self.value(expr);
            }
            Stmt::Block(statements) => self.block(statements),
            Stmt::If {
                condition,
                then,
                otherwise,
            } => {
                let (no, end) = (self.label(), self.label());
                self.branch(condition, false, no);
                self.block(then);
                if !otherwise.is_empty() {
                    self.jump(end);
                }
                self.place(no);
                self.block(otherwise);
                self.place(end);
            }
            Stmt::Loop {
                before,
                body,
                update,
                after,
            } => {
                let (start, next, end) = (self.label(), self.label(), self.label());
                if let Some(condition) = before {
                    self.branch(condition, false, end);
                }
                self.place(start);
                self.emit(Op::Round, NOWHERE);
                self.loops.push((end, next));
                self.block(body);
                self.loops.pop();
                self.place(next);
                for expr in update {
                    let free = self.free;
                    self.value(expr);
                    self.free = free;
                }
                if let Some(condition) = after {
                    self.branch(condition, false, end);
                }
                // Checked again here, so that a round has a single jump.
                match before {
                    Some(condition) => self.branch(condition, true, start),
                    None => self.jump(start),
                }
                self.place(end);
            }
            Stmt::Break(level) => {
                let (end, _) = self.loops[self.loops.len() - 1 - level];
                self.jump(end);
            }
            Stmt::Continue(level) => {
                let (_, next) = self.loops[self.loops.len() - 1 - level];
                self.jump(next);
            }
            Stmt::Return(Some(expr)) => {
                let src = self.value(expr);
                self.emit(Op::Return { src }, expr.span);
            }
            Stmt::Return(None) => {
                let src = self.temporary();
                self.load(Value::Null, src);
                self.emit(Op::Return { src }, NOWHERE);
            }
            Stmt::ForIn { .. }
            | Stmt::AssignMany { .. }
            | Stmt::Switch { .. }
            | Stmt::Try { .. }
            | Stmt::With { .. }
            | Stmt::Throw(_)
            | Stmt::Assert { .. } => {
                self.code.statements.push(Statement {
                    tree: statement,
                    loops: self.loops.clone(),
                });
                let statement = self.code.statements.len() as u32 - 1;
                self.emit(Op::Run { statement }, NOWHERE);
            }
        }
    }
}

/// Whether an expression could change a local variable that no closure shares.
fn changes_locals(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Null
        | ExprKind::Boolean(_)
        | ExprKind::Integer(_)
        | ExprKind::Long(_)
        | ExprKind::Float(_)
        | ExprKind::Double(_)
        | ExprKind::Constant(_)
        | ExprKind::Class(_)
        | ExprKind::Read(_) => false,
        ExprKind::Operate(_, left, right)
        | ExprKind::Compare { left, right, .. }
        | ExprKind::And(left, right)
        | ExprKind::Or(left, right) => changes_locals(left) || changes_locals(right),
        ExprKind::Not(value) => changes_locals(value),
        ExprKind::Call { args, .. } => args.iter().any(changes_locals),
        _ => true,
    }
}
