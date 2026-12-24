//! Code for the register machine, and the compiler that makes it from the tree.
//!
//! The registers of a method are its local variables, followed by temporary
//! values.

use std::cell::Cell;
use std::rc::Rc;

use rustgroovy_ast::Access;
use rustgroovy_diagnostics::Span;
use rustgroovy_runtime::{Class, Operator, Text, Value, script_has_method};
use rustgroovy_sema::hir::{
    self, Case, Catch, Comparison, Expr, ExprKind, Items, Place, Stmt, Variable,
};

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
    /// Like `Call` for a method of the object in `start`. The arguments follow.
    CallMethod {
        site: u32,
        dst: Register,
        start: Register,
    },
    /// `object*.name(args)`
    CallEach {
        site: u32,
        dst: Register,
        start: Register,
    },
    CallSuper {
        site: u32,
        dst: Register,
        start: Register,
    },
    /// Creates an object. The arguments follow the object around it, if any.
    New {
        new: u32,
        dst: Register,
        start: Register,
    },
    /// `this(args)` or `super(args)` at the start of a constructor.
    Construct {
        is_super: bool,
        args: u16,
        start: Register,
    },
    /// A variable that closures share, or a field of `this`.
    ReadShared {
        dst: Register,
        slot: Register,
    },
    WriteShared {
        slot: Register,
        src: Register,
        class: u32,
    },
    ReadField {
        dst: Register,
        slot: Register,
    },
    WriteField {
        slot: Register,
        src: Register,
        class: u32,
    },
    This {
        dst: Register,
    },
    /// `object.name`
    Get {
        property: u32,
        dst: Register,
        object: Register,
    },
    /// `object*.name`
    GetEach {
        property: u32,
        dst: Register,
        object: Register,
    },
    /// `object.name = value`
    Set {
        property: u32,
        object: Register,
        src: Register,
    },
    GetIndex {
        dst: Register,
        object: Register,
        index: Register,
    },
    SetIndex {
        object: Register,
        index: Register,
        src: Register,
    },
    /// Writes null and jumps if the value is null.
    JumpNull {
        dst: Register,
        src: Register,
        to: u32,
    },
    Return {
        src: Register,
    },
    /// The end of code without `return`.
    End,
    /// Evaluates an expression that has no instruction of its own from the
    /// values of its parts, see `Interpreter::apply`.
    Apply {
        expr: u32,
        dst: Register,
        left: Register,
        right: Register,
    },
    /// A call that has no instruction of its own.
    CallSpecial {
        call: u32,
        dst: Register,
        start: Register,
    },
    /// A list of the values in a row of registers.
    List {
        dst: Register,
        start: Register,
        count: u16,
    },
    Append {
        list: Register,
        src: Register,
    },
    /// `*value` in a list or in arguments.
    AppendAll {
        list: Register,
        src: Register,
    },
    Map {
        dst: Register,
    },
    Put {
        map: Register,
        key: Register,
        src: Register,
    },
    /// `*: value` in a map.
    PutAll {
        map: Register,
        src: Register,
    },
    GString {
        text: u32,
        dst: Register,
        start: Register,
    },
    /// The range between a register and the one after it.
    Range {
        dst: Register,
        from: Register,
        exclude_from: bool,
        exclude_to: bool,
    },
    Closure {
        closure: u32,
        dst: Register,
    },
    /// Replaces a value by its text. The name of a member must not be null.
    Text {
        value: Register,
        is_name: bool,
    },
    /// `object."$name"`
    GetNamed {
        dst: Register,
        object: Register,
        name: Register,
        each: bool,
    },
    /// `object."$name" = value`
    SetNamed {
        object: Register,
        name: Register,
        src: Register,
    },
    /// Starts to go through the items of a value. The register after it gets the
    /// iterator that the value made.
    Items {
        src: Register,
    },
    /// Like `Items` for the range between a register and the one after it.
    RangeItems {
        from: Register,
        exclude_from: bool,
        exclude_to: bool,
    },
    /// Starts the round for the next item, or jumps if there is none.
    Next {
        round: u32,
        to: u32,
    },
    EndItems,
    /// Jumps if a `case` with this value matches.
    JumpCase {
        value: Register,
        subject: Register,
        to: u32,
    },
    /// Writes an item of the value of a multiple assignment.
    Item {
        dst: Register,
        src: Register,
        index: u16,
    },
    /// Gives a new variable without a register of its own its first value.
    Declare {
        src: Register,
        variable: u32,
    },
    Throw {
        src: Register,
    },
    /// Starts an assertion. `mark` gets the number of values that others noted.
    Assert {
        mark: Register,
    },
    /// Notes a value for the message of an assertion.
    Record {
        src: Register,
        column: u32,
    },
    /// Throws the error of an assertion. The values for its message, if it has
    /// one, start at `start`.
    Fail {
        statement: u32,
        mark: Register,
        start: Register,
    },
    EndAssert {
        mark: Register,
    },
    /// Faults go to `to` until `EndTry`, and are pending there.
    Try {
        to: u32,
    },
    EndTry,
    /// Goes on in the `catch` block for the pending fault, or throws it again.
    Catch {
        catches: u32,
    },
    /// Enters a `finally` block without a fault.
    Finally,
    /// Throws the fault that was pending when the `finally` block started.
    EndFinally,
    /// Leaves a `finally` block in another way, which drops that fault.
    Forget,
    /// Closes the resource of a `try`. A fault that is pending wins over one here.
    Close {
        variable: u32,
    },
}

/// The arguments that are written as casts, with the classes of those.
pub(crate) type Casts = Vec<(usize, Class)>;

/// A call of a method by its name.
pub(crate) struct Site<'a> {
    pub(crate) name: &'a str,
    pub(crate) functions: &'a [usize],
    pub(crate) args: usize,
    pub(crate) casts: Casts,
    /// The only method that can be meant, if the registers of the arguments can
    /// become its parameters.
    pub(crate) direct: Option<&'a hir::Function>,
    /// The method that the last call found, if the object was of a script class.
    pub(crate) found: Cell<Option<Found<'a>>>,
}

/// The method that a call means, as long as there are no categories and
/// nothing was added through `metaClass`.
#[derive(Clone, Copy)]
pub(crate) struct Found<'a> {
    pub(crate) key: Key,
    /// `None` if the registers of the arguments cannot become its parameters,
    /// or if the choice depends on more than the name.
    pub(crate) method: Option<&'a hir::Function>,
}

/// A use of a property by its name.
pub(crate) struct Property<'a> {
    pub(crate) name: &'a str,
    /// What the last use found, if the object was of a script class.
    pub(crate) found: Cell<Option<(Key, Member<'a>)>>,
}

/// The class of an object and that of the code that uses it.
pub(crate) type Key = (usize, Option<usize>);

/// What a property means, under the same conditions as for [`Found`].
#[derive(Clone, Copy)]
pub(crate) enum Member<'a> {
    /// The field with this number. New values have to fit the class.
    Field(usize, Class),
    Getter(&'a hir::Function),
    /// Something that takes a search each time.
    Other,
}

/// A call through [`Op::CallSpecial`]. The registers hold the parts before the
/// arguments, and then those, or a list of them if some are spread.
pub(crate) struct Special<'a> {
    pub(crate) expr: &'a Expr,
    /// The number of parts before the arguments.
    pub(crate) head: usize,
    pub(crate) args: usize,
    pub(crate) is_spread: bool,
    pub(crate) casts: Casts,
}

/// A `new Type(args)`.
pub(crate) struct New<'a> {
    pub(crate) class: Class,
    pub(crate) args: usize,
    pub(crate) has_outer: bool,
    pub(crate) constant: Option<&'a (String, i32)>,
}

/// The variable of a `for (x in y)`.
pub(crate) struct Round {
    pub(crate) slot: usize,
    pub(crate) class: Class,
    pub(crate) shared: bool,
    /// Holds the item before its conversion.
    pub(crate) item: Register,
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
    pub(crate) news: Vec<New<'a>>,
    pub(crate) properties: Vec<Property<'a>>,
    pub(crate) exprs: Vec<&'a Expr>,
    pub(crate) specials: Vec<Special<'a>>,
    /// The literal parts of each GString, and the number of its values.
    pub(crate) texts: Vec<(&'a Rc<[Text]>, usize)>,
    pub(crate) rounds: Vec<Round>,
    pub(crate) asserts: Vec<&'a Stmt>,
    /// The `catch` blocks of each `try`, and where their code starts.
    pub(crate) catches: Vec<Vec<(&'a Catch, usize)>>,
}

/// Compiles a body. Returns `None` if it needs too many registers.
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
        scopes: Vec::new(),
        yields: Vec::new(),
    };
    compiler.block(&body.statements);
    compiler.emit(Op::End, NOWHERE);
    let Compiler {
        mut code, labels, ..
    } = compiler;
    if code.registers > usize::from(Register::MAX) {
        return None;
    }
    for op in &mut code.ops {
        if let Op::Jump { to }
        | Op::JumpIf { to, .. }
        | Op::JumpNull { to, .. }
        | Op::JumpCompare { to, .. }
        | Op::JumpCompareInteger { to, .. }
        | Op::Next { to, .. }
        | Op::JumpCase { to, .. }
        | Op::Try { to } = op
        {
            *to = labels[*to as usize] as u32;
        }
    }
    for (_, to) in code.catches.iter_mut().flatten() {
        *to = labels[*to];
    }
    Some(code)
}

/// For instructions that cannot fail.
const NOWHERE: Span = Span { start: 0, end: 0 };

/// A place in the code that may not be known yet.
type Label = usize;

/// What is around the code that the compiler makes, as far as leaving it early
/// takes more than a jump.
enum Scope {
    /// A loop or `switch`, which `break` counts as a level.
    Level {
        end: Label,
        /// Where `continue` goes.
        next: Label,
        has_items: bool,
    },
    /// The part of a `try` whose faults its `catch` blocks handle.
    Catching,
    /// The part of a `try` that its `finally` block follows.
    Finally {
        start: Label,
        /// The number of the exit to take after the block, or 0 to go on.
        exit: Register,
        /// Holds the value of a `return` meanwhile.
        result: Register,
        exits: Vec<Exit>,
    },
    InFinally,
}

/// A way out of scopes. Levels are numbers of scopes.
#[derive(Clone, Copy)]
enum Exit {
    Break(usize),
    Continue(usize),
    Return(Register, Span),
}

struct Compiler<'a, 'c> {
    program: &'a hir::Program,
    constants: &'c [Value],
    code: Code<'a>,
    /// The first register that is not in use.
    free: usize,
    labels: Vec<usize>,
    /// The closest one last.
    scopes: Vec<Scope>,
    /// Where the switch expressions around the code put their values.
    yields: Vec<Register>,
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

    /// Like `value`, for an operand that must stay the same although what comes
    /// next could be `changing` local variables.
    fn operand(&mut self, expr: &'a Expr, changing: bool) -> Register {
        if !changing {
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
                let (op, left) = (*op, self.operand(left, changes_locals(right)));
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
                let left = self.operand(left, changes_locals(right));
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
            ExprKind::Declare(variable, value) => {
                match (value, *variable) {
                    (Some(value), _) => self.value_in(value, dst),
                    (None, Variable::Shared(_, class)) => self.load(default_value(class), dst),
                    (None, _) => self.load(Value::Null, dst),
                }
                let declare = Op::Declare {
                    src: dst,
                    variable: self.variable(*variable),
                };
                self.emit(declare, span);
                self.read(*variable, dst, span);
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
            } if is_plain(args) => {
                let start = self.values(args);
                let site = self.site(name, functions, args);
                self.emit(Op::Call { site, dst, start }, span);
            }
            ExprKind::CallMethod {
                object,
                name,
                args,
                access,
            } if is_simple(args) || (is_plain(args) && *access != Access::Spread) => {
                let start = self.temporary();
                self.value_in(object, start);
                let end = self.label();
                if *access != Access::Plain {
                    self.jump_null(dst, start, end);
                }
                self.values(args);
                let site = self.site(name, &[], args);
                let op = match access {
                    Access::Spread => Op::CallEach { site, dst, start },
                    _ => Op::CallMethod { site, dst, start },
                };
                self.emit(op, span);
                self.place(end);
            }
            ExprKind::CallSuper(name, args) if is_simple(args) => {
                let start = self.values(args);
                let site = self.site(name, &[], args);
                self.emit(Op::CallSuper { site, dst, start }, span);
            }
            ExprKind::New {
                class,
                args,
                outer,
                constant,
            } if is_simple(args) => {
                let start = self.free as Register;
                if let Some(outer) = outer {
                    let register = self.temporary();
                    self.value_in(outer, register);
                }
                self.values(args);
                self.code.news.push(New {
                    class: *class,
                    args: args.len(),
                    has_outer: outer.is_some(),
                    constant: constant.as_ref(),
                });
                let new = self.code.news.len() as u32 - 1;
                self.emit(Op::New { new, dst, start }, span);
            }
            ExprKind::CallConstructor { is_super, args } if is_simple(args) => {
                let op = Op::Construct {
                    is_super: *is_super,
                    args: args.len() as u16,
                    start: self.values(args),
                };
                self.emit(op, span);
                self.load(Value::Null, dst);
            }
            ExprKind::This => self.emit(Op::This { dst }, span),
            ExprKind::Elvis(value, otherwise) => {
                let end = self.label();
                self.value_in(value, dst);
                let op = Op::JumpIf {
                    when: true,
                    src: dst,
                    to: end as u32,
                };
                self.emit(op, span);
                self.value_in(otherwise, dst);
                self.place(end);
            }
            ExprKind::Property {
                object,
                name,
                access,
            } => {
                let object = self.value(object);
                let end = self.label();
                if *access != Access::Plain {
                    self.jump_null(dst, object, end);
                }
                let property = self.property(name);
                let op = match access {
                    Access::Spread => Op::GetEach {
                        property,
                        dst,
                        object,
                    },
                    _ => Op::Get {
                        property,
                        dst,
                        object,
                    },
                };
                self.emit(op, span);
                self.place(end);
            }
            ExprKind::SetProperty {
                object,
                name,
                value,
                safe,
            } => {
                self.value_in(value, dst);
                let object = self.value(object);
                let end = self.label();
                if *safe {
                    self.jump_null(object, object, end);
                }
                let op = Op::Set {
                    property: self.property(name),
                    object,
                    src: dst,
                };
                self.emit(op, span);
                self.place(end);
            }
            ExprKind::Index {
                object,
                index,
                safe,
            } => {
                let object = self.operand(object, changes_locals(index));
                let end = self.label();
                if *safe {
                    self.jump_null(dst, object, end);
                }
                let index = self.value(index);
                self.emit(Op::GetIndex { dst, object, index }, span);
                self.place(end);
            }
            ExprKind::SetIndex {
                object,
                index,
                value,
                safe,
            } => {
                let (object, index) = self.item(object, index, changes_locals(value));
                self.value_in(value, dst);
                let end = self.label();
                if *safe {
                    self.jump_null(object, object, end);
                }
                let src = dst;
                self.emit(Op::SetIndex { object, index, src }, span);
                self.place(end);
            }
            ExprKind::UpdatePlace(place, op, value) => {
                let old = self.temporary();
                let parts = self.open_place(place, changes_locals(value), old, span);
                let right = self.value(value);
                let op = Op::Operate {
                    op: *op,
                    dst,
                    left: old,
                    right,
                };
                self.emit(op, span);
                self.write_place(place, parts, dst, span);
            }
            ExprKind::ElvisPlace(place, value) => {
                let old = self.temporary();
                let parts = self.open_place(place, changes_locals(value), old, span);
                let end = self.label();
                let op = Op::JumpIf {
                    when: true,
                    src: old,
                    to: end as u32,
                };
                self.emit(op, span);
                self.value_in(value, old);
                self.place(end);
                self.write_place(place, parts, old, span);
                self.emit(Op::Move { dst, src: old }, span);
            }
            ExprKind::StepPlace {
                place,
                prefix,
                increment,
            } => {
                let slot = self.temporary();
                let parts = self.open_place(place, false, slot, span);
                let op = Op::Step {
                    increment: *increment,
                    prefix: *prefix,
                    dst,
                    slot,
                    class: self.class(Class::Object),
                };
                self.emit(op, span);
                self.write_place(place, parts, slot, span);
            }
            ExprKind::Call { args, .. } | ExprKind::CallSuper(_, args) => {
                self.special(expr, 0, args, None, dst);
            }
            ExprKind::CallConstructor { args, .. } => self.special(expr, 0, args, None, dst),
            ExprKind::CallMethod {
                object,
                args,
                access,
                ..
            } => {
                let start = self.temporary();
                self.value_in(object, start);
                let end = self.label();
                if *access != Access::Plain {
                    self.jump_null(dst, start, end);
                }
                self.special(expr, 1, args, None, dst);
                self.place(end);
            }
            ExprKind::New { args, outer, .. } => {
                if let Some(outer) = outer {
                    let register = self.temporary();
                    self.value_in(outer, register);
                }
                self.special(expr, usize::from(outer.is_some()), args, None, dst);
            }
            ExprKind::CallFunctional(call) => {
                let object = self.temporary();
                self.value_in(&call.object, object);
                self.special(expr, 1, &call.args, None, dst);
            }
            ExprKind::Computed(member) => {
                let object = self.temporary();
                match &member.object {
                    Some(value) => self.value_in(value, object),
                    None => self.load(Value::Null, object),
                }
                let name = self.name(&member.name);
                let end = self.label();
                let skip = (member.access != Access::Plain).then_some(end);
                if let Some(args) = &member.args {
                    self.special(expr, 2, args, skip, dst);
                } else {
                    if skip.is_some() {
                        self.jump_null(dst, object, end);
                    }
                    let op = Op::GetNamed {
                        dst,
                        object,
                        name,
                        each: member.access == Access::Spread,
                    };
                    self.emit(op, span);
                }
                self.place(end);
            }
            ExprKind::SetComputed {
                object,
                name,
                value,
                safe,
            } => {
                self.value_in(value, dst);
                let object = self.operand(object, changes_locals(name));
                let name = self.name(name);
                let end = self.label();
                if *safe {
                    self.jump_null(object, object, end);
                }
                let src = dst;
                self.emit(Op::SetNamed { object, name, src }, span);
                self.place(end);
            }
            ExprKind::List(items) => self.list(items, dst),
            ExprKind::Map(entries) => self.map(entries, dst),
            ExprKind::GString { texts, values } => {
                let start = self.values(values);
                self.code.texts.push((texts, values.len()));
                let text = self.code.texts.len() as u32 - 1;
                self.emit(Op::GString { text, dst, start }, span);
            }
            ExprKind::Range(range) => {
                let (from, to) = (self.temporary(), self.temporary());
                self.value_in(&range.from, from);
                self.value_in(&range.to, to);
                let op = Op::Range {
                    dst,
                    from,
                    exclude_from: range.exclude_from,
                    exclude_to: range.exclude_to,
                };
                self.emit(op, span);
            }
            ExprKind::Closure(index) => {
                let closure = *index as u32;
                self.emit(Op::Closure { closure, dst }, span);
            }
            ExprKind::Record(column, value) => {
                self.value_in(value, dst);
                let column = *column as u32;
                self.emit(Op::Record { src: dst, column }, span);
            }
            ExprKind::Attribute { object, access, .. } => {
                let object = self.value(object);
                let end = self.label();
                if *access != Access::Plain {
                    self.jump_null(dst, object, end);
                }
                self.apply(expr, dst, object, object);
                self.place(end);
            }
            ExprKind::SetAttribute { object, value, .. } => {
                self.value_in(value, dst);
                let object = self.value(object);
                self.apply(expr, dst, object, dst);
            }
            ExprKind::Find(left, right)
            | ExprKind::Match(left, right)
            | ExprKind::JavaEquals(left, right)
            | ExprKind::In(left, right) => {
                let left = self.operand(left, changes_locals(right));
                let right = self.value(right);
                self.apply(expr, dst, left, right);
            }
            ExprKind::MethodPointer(value, _)
            | ExprKind::Negate(value)
            | ExprKind::PlusSign(value)
            | ExprKind::BitNot(value)
            | ExprKind::Cast(_, value)
            | ExprKind::Widen(_, value)
            | ExprKind::As(_, value)
            | ExprKind::ImmutableCopy(value)
            | ExprKind::NewArray(_, value)
            | ExprKind::Unbox { value, .. }
            | ExprKind::InstanceOf(_, value) => {
                let value = self.value(value);
                self.apply(expr, dst, value, value);
            }
            ExprKind::Switch(statements) => {
                // `dst` can be a variable that the statements still use.
                let src = self.temporary();
                self.yields.push(src);
                self.block(statements);
                self.yields.pop();
                self.emit(Op::Move { dst, src }, span);
            }
            ExprKind::Outer(_) | ExprKind::SuperProperty(_) | ExprKind::ThisClosure => {
                self.apply(expr, dst, dst, dst);
            }
            ExprKind::Null
            | ExprKind::Boolean(_)
            | ExprKind::Integer(_)
            | ExprKind::Long(_)
            | ExprKind::Float(_)
            | ExprKind::Double(_)
            | ExprKind::Constant(_)
            | ExprKind::Class(_) => unreachable!("literals are loaded"),
            ExprKind::Spread(_) => unreachable!("only lists and arguments are spread"),
        }
        self.free = free;
    }

    fn apply(&mut self, expr: &'a Expr, dst: Register, left: Register, right: Register) {
        self.code.exprs.push(expr);
        let op = Op::Apply {
            expr: self.code.exprs.len() as u32 - 1,
            dst,
            left,
            right,
        };
        self.emit(op, expr.span);
    }

    /// Compiles the arguments of a call and the call. The parts before them are
    /// in the last `head` registers. Goes to `skip` instead of calling if the
    /// first part is null.
    fn special(
        &mut self,
        expr: &'a Expr,
        head: usize,
        args: &'a [Expr],
        skip: Option<Label>,
        dst: Register,
    ) {
        let start = (self.free - head) as Register;
        let is_spread = !is_plain(args);
        if is_spread {
            let list = self.temporary();
            self.list(args, list);
        } else {
            self.values(args);
        }
        if let Some(end) = skip {
            self.jump_null(dst, start, end);
        }
        self.code.specials.push(Special {
            expr,
            head,
            args: args.len(),
            is_spread,
            casts: match is_spread {
                true => Vec::new(),
                false => casts(args),
            },
        });
        let call = self.code.specials.len() as u32 - 1;
        self.emit(Op::CallSpecial { call, dst, start }, expr.span);
    }

    fn list(&mut self, items: &'a [Expr], dst: Register) {
        if is_plain(items) {
            let start = self.values(items);
            let count = items.len() as u16;
            self.emit(Op::List { dst, start, count }, NOWHERE);
            return;
        }
        // Groovy evaluates the values that are spread after all others.
        let start = self.free as Register;
        self.free += items.len();
        self.code.registers = self.code.registers.max(self.free);
        for (item, register) in items.iter().zip(start..) {
            if !matches!(item.kind, ExprKind::Spread(_)) {
                self.value_in(item, register);
            }
        }
        for (item, register) in items.iter().zip(start..) {
            if let ExprKind::Spread(value) = &item.kind {
                self.value_in(value, register);
            }
        }
        let list = dst;
        self.emit(
            Op::List {
                dst,
                start,
                count: 0,
            },
            NOWHERE,
        );
        for (item, src) in items.iter().zip(start..) {
            let op = match item.kind {
                ExprKind::Spread(_) => Op::AppendAll { list, src },
                _ => Op::Append { list, src },
            };
            self.emit(op, item.span);
        }
    }

    fn map(&mut self, entries: &'a [(Option<Expr>, Expr)], dst: Register) {
        let map = dst;
        self.emit(Op::Map { dst }, NOWHERE);
        for (key, value) in entries {
            let free = self.free;
            if let Some(key_expr) = key {
                let key = self.operand(key_expr, changes_locals(value));
                let src = self.value(value);
                self.emit(Op::Put { map, key, src }, key_expr.span);
            } else {
                let src = self.value(value);
                self.emit(Op::PutAll { map, src }, value.span);
            }
            self.free = free;
        }
    }

    /// Evaluates the name of a member.
    fn name(&mut self, expr: &'a Expr) -> Register {
        let value = self.temporary();
        self.value_in(expr, value);
        let is_name = true;
        self.emit(Op::Text { value, is_name }, expr.span);
        value
    }

    fn assert(&mut self, statement: &'a Stmt) {
        let Stmt::Assert {
            condition,
            text,
            values,
            ..
        } = statement
        else {
            unreachable!("only assertions are compiled here");
        };
        let (mark, end) = (self.temporary(), self.label());
        self.emit(Op::Assert { mark }, NOWHERE);
        self.branch(condition, true, end);
        let start = self.free as Register;
        if text.is_ok()
            && let Some(message) = message_of(statement)
        {
            for (_, expr) in values {
                let value = self.temporary();
                self.value_in(expr, value);
                let is_name = false;
                self.emit(Op::Text { value, is_name }, condition.span);
            }
            let register = self.temporary();
            self.value_in(message, register);
        }
        self.code.asserts.push(statement);
        let op = Op::Fail {
            statement: self.code.asserts.len() as u32 - 1,
            mark,
            start,
        };
        self.emit(op, condition.span);
        self.place(end);
        self.emit(Op::EndAssert { mark }, NOWHERE);
    }

    /// Evaluates expressions into registers in a row and returns the first.
    fn values(&mut self, exprs: &'a [Expr]) -> Register {
        let start = self.free as Register;
        for expr in exprs {
            let register = self.temporary();
            self.value_in(expr, register);
        }
        start
    }

    fn site(&mut self, name: &'a str, functions: &'a [usize], args: &'a [Expr]) -> u32 {
        self.code.sites.push(Site {
            name,
            functions,
            args: args.len(),
            casts: casts(args),
            direct: self.direct(name, functions, args.len()),
            found: Cell::new(None),
        });
        self.code.sites.len() as u32 - 1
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

    fn property(&mut self, name: &'a str) -> u32 {
        let found = Cell::new(None);
        self.code.properties.push(Property { name, found });
        self.code.properties.len() as u32 - 1
    }

    fn jump_null(&mut self, dst: Register, src: Register, end: Label) {
        let to = end as u32;
        self.emit(Op::JumpNull { dst, src, to }, NOWHERE);
    }

    /// Evaluates the parts of `object[index]` like `operand`.
    fn item(&mut self, object: &'a Expr, index: &'a Expr, changing: bool) -> Parts {
        let object = self.operand(object, changing || changes_locals(index));
        (object, self.operand(index, changing))
    }

    /// Reads a place whose parts are evaluated like `operand`.
    fn open_place(&mut self, place: &'a Place, changing: bool, dst: Register, span: Span) -> Parts {
        match place {
            Place::Property(object, name) => {
                let object = self.operand(object, changing);
                let property = self.property(name);
                let op = Op::Get {
                    property,
                    dst,
                    object,
                };
                self.emit(op, span);
                (object, object)
            }
            Place::Index(object, index) => {
                let (object, index) = self.item(object, index, changing);
                self.emit(Op::GetIndex { dst, object, index }, span);
                (object, index)
            }
            Place::Computed(object, name) => {
                let object = self.operand(object, true);
                let op = Op::GetNamed {
                    dst,
                    object,
                    name: self.name(name),
                    each: false,
                };
                self.emit(op, span);
                (object, object)
            }
        }
    }

    fn write_place(&mut self, place: &'a Place, (object, index): Parts, src: Register, span: Span) {
        let op = match place {
            Place::Property(_, name) => Op::Set {
                property: self.property(name),
                object,
                src,
            },
            // Groovy evaluates the name again.
            Place::Computed(_, name) => Op::SetNamed {
                object,
                name: self.name(name),
                src,
            },
            Place::Index(..) => Op::SetIndex { object, index, src },
        };
        self.emit(op, span);
    }

    fn read(&mut self, variable: Variable, dst: Register, span: Span) {
        let op = match variable {
            Variable::Shared(slot, _) => Op::ReadShared {
                dst,
                slot: slot as Register,
            },
            Variable::Field(slot, _) => Op::ReadField {
                dst,
                slot: slot as Register,
            },
            _ => Op::Read {
                dst,
                variable: self.variable(variable),
            },
        };
        self.emit(op, span);
    }

    fn write(&mut self, variable: Variable, src: Register, span: Span) {
        let op = match variable {
            Variable::Shared(slot, class) => Op::WriteShared {
                slot: slot as Register,
                src,
                class: self.class(class),
            },
            Variable::Field(slot, class) => Op::WriteField {
                slot: slot as Register,
                src,
                class: self.class(class),
            },
            _ => Op::Write {
                src,
                variable: self.variable(variable),
            },
        };
        self.emit(op, span);
    }

    fn direct(&self, name: &str, functions: &[usize], args: usize) -> Option<&'a hir::Function> {
        let &[index] = functions else {
            return None;
        };
        let function = &self.program.functions[index];
        // More code can replace a method.
        let is_final = self.program.kept.is_none();
        let fits = takes_registers(function, args, 0);
        (fits && is_final && !script_has_method(name)).then_some(function)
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
                let left = self.operand(left, changes_locals(right));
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
                self.level(end, next, false, |this| this.block(body));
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
            Stmt::Break(level) => self.exit(Exit::Break(self.scope_of(*level))),
            Stmt::Yield(level, value) => {
                let src = self.value(value);
                let dst = *self.yields.last().expect("the resolver checked this");
                self.emit(Op::Move { dst, src }, value.span);
                self.exit(Exit::Break(self.scope_of(*level)));
            }
            Stmt::Continue(level) => self.exit(Exit::Continue(self.scope_of(*level))),
            Stmt::Return(Some(expr)) => {
                let src = self.value(expr);
                self.exit(Exit::Return(src, expr.span));
            }
            Stmt::Return(None) => {
                let src = self.temporary();
                self.load(Value::Null, src);
                self.exit(Exit::Return(src, NOWHERE));
            }
            Stmt::ForIn {
                slot,
                class,
                shared,
                items,
                body,
            } => self.for_in((*slot, *class, *shared), items, body),
            Stmt::AssignMany { variables, value } => self.assign_many(variables, value),
            Stmt::Switch { subject, cases } => self.switch(subject, cases),
            Stmt::Try {
                body,
                catches,
                finally,
            } => {
                let run = |this: &mut Self| match &catches[..] {
                    [] => this.block(body),
                    _ => this.catching(body, catches),
                };
                match &finally[..] {
                    [] => run(self),
                    _ => self.finally(run, |this| this.block(finally)),
                }
            }
            Stmt::With {
                resource,
                declaration,
                body,
            } => {
                let free = self.free;
                self.value(declaration);
                self.free = free;
                let variable = self.variable(*resource);
                self.finally(
                    |this| this.block(body),
                    |this| this.emit(Op::Close { variable }, declaration.span),
                );
            }
            Stmt::Throw(expr) => {
                let src = self.value(expr);
                self.emit(Op::Throw { src }, expr.span);
            }
            Stmt::Assert { .. } => self.assert(statement),
        }
    }

    /// Compiles the inside of a loop or `switch`.
    fn level(&mut self, end: Label, next: Label, has_items: bool, inside: impl FnOnce(&mut Self)) {
        self.scopes.push(Scope::Level {
            end,
            next,
            has_items,
        });
        inside(self);
        self.scopes.pop();
    }

    /// The number of the loop or `switch` this many levels out.
    fn scope_of(&self, level: usize) -> usize {
        let scopes = self.scopes.iter().enumerate().rev();
        let mut levels = scopes.filter(|(_, scope)| matches!(scope, Scope::Level { .. }));
        let (index, _) = levels.nth(level).expect("the resolver counted the levels");
        index
    }

    /// Leaves the scopes up to the target of an exit. If there is a `finally`
    /// block on the way, the rest follows after it.
    fn exit(&mut self, mut exit: Exit) {
        let inside = match exit {
            Exit::Break(level) | Exit::Continue(level) => level + 1,
            Exit::Return(..) => 0,
        };
        for index in (inside..self.scopes.len()).rev() {
            match &mut self.scopes[index] {
                Scope::Level { has_items, .. } => {
                    if *has_items {
                        self.emit(Op::EndItems, NOWHERE);
                    }
                }
                Scope::Catching => self.emit(Op::EndTry, NOWHERE),
                Scope::InFinally => self.emit(Op::Forget, NOWHERE),
                Scope::Finally {
                    start,
                    exit: number,
                    result,
                    exits,
                } => {
                    let (start, number, dst) = (*start, *number, *result);
                    let returned = exit;
                    if let Exit::Return(src, _) = &mut exit {
                        *src = dst;
                    }
                    exits.push(exit);
                    let count = exits.len() as i32;
                    if let Exit::Return(src, _) = returned {
                        self.emit(Op::Move { dst, src }, NOWHERE);
                    }
                    self.load(Value::Integer(count), number);
                    self.emit(Op::EndTry, NOWHERE);
                    self.emit(Op::Finally, NOWHERE);
                    self.jump(start);
                    return;
                }
            }
        }
        match exit {
            Exit::Return(src, span) => self.emit(Op::Return { src }, span),
            Exit::Break(level) | Exit::Continue(level) => {
                let Scope::Level { end, next, .. } = self.scopes[level] else {
                    unreachable!("only loops and switches are levels");
                };
                self.jump(if matches!(exit, Exit::Break(_)) {
                    end
                } else {
                    next
                });
            }
        }
    }

    fn try_to(&mut self, label: Label) {
        self.emit(Op::Try { to: label as u32 }, NOWHERE);
    }

    /// Compiles a `try` with `catch` blocks.
    fn catching(&mut self, body: &'a [Stmt], catches: &'a [Catch]) {
        let (caught, end) = (self.label(), self.label());
        self.try_to(caught);
        self.scopes.push(Scope::Catching);
        self.block(body);
        self.scopes.pop();
        self.emit(Op::EndTry, NOWHERE);
        self.jump(end);
        self.place(caught);
        let blocks: Vec<_> = catches.iter().map(|catch| (catch, self.label())).collect();
        self.code.catches.push(blocks.clone());
        let catches = self.code.catches.len() as u32 - 1;
        self.emit(Op::Catch { catches }, NOWHERE);
        for (catch, start) in blocks {
            self.place(start);
            self.block(&catch.body);
            self.jump(end);
        }
        self.place(end);
    }

    /// Compiles code that `last` follows however it ends. There is one copy of
    /// `last`, and its register `exit` tells where to go on afterwards.
    fn finally(&mut self, body: impl FnOnce(&mut Self), last: impl FnOnce(&mut Self)) {
        let (failed, start) = (self.label(), self.label());
        let (exit, result) = (self.temporary(), self.temporary());
        self.try_to(failed);
        self.scopes.push(Scope::Finally {
            start,
            exit,
            result,
            exits: Vec::new(),
        });
        body(self);
        let Some(Scope::Finally { exits, .. }) = self.scopes.pop() else {
            unreachable!("scopes are left in order");
        };
        self.load(Value::Integer(0), exit);
        self.emit(Op::EndTry, NOWHERE);
        self.emit(Op::Finally, NOWHERE);
        self.place(failed);
        self.place(start);
        self.scopes.push(Scope::InFinally);
        last(self);
        self.scopes.pop();
        self.emit(Op::EndFinally, NOWHERE);
        for (index, way) in exits.into_iter().enumerate() {
            let other = self.label();
            let op = Op::JumpCompareInteger {
                op: Comparison::NotEqual,
                primitive: true,
                when: true,
                left: exit,
                right: index as i32 + 1,
                to: other as u32,
            };
            self.emit(op, NOWHERE);
            self.exit(way);
            self.place(other);
        }
    }

    fn for_in(
        &mut self,
        (slot, class, shared): (usize, Class, bool),
        items: &'a Items,
        body: &'a [Stmt],
    ) {
        let (first, second) = (self.temporary(), self.temporary());
        let span = match items {
            Items::Value(expr) => {
                self.value_in(expr, first);
                self.emit(Op::Items { src: first }, expr.span);
                expr.span
            }
            Items::Range(range) => {
                self.value_in(&range.from, first);
                self.value_in(&range.to, second);
                let span = range.from.span.to(range.to.span);
                let op = Op::RangeItems {
                    from: first,
                    exclude_from: range.exclude_from,
                    exclude_to: range.exclude_to,
                };
                self.emit(op, span);
                span
            }
        };
        let item = self.temporary();
        self.code.rounds.push(Round {
            slot,
            class,
            shared,
            item,
        });
        let round = self.code.rounds.len() as u32 - 1;
        let (next, end) = (self.label(), self.label());
        self.place(next);
        let to = end as u32;
        self.emit(Op::Next { round, to }, span);
        self.level(end, next, true, |this| this.block(body));
        self.jump(next);
        self.place(end);
        self.emit(Op::EndItems, NOWHERE);
    }

    /// `(a, b) = value`
    fn assign_many(&mut self, variables: &[(Variable, bool)], value: &'a Expr) {
        let (src, dst) = (self.temporary(), self.temporary());
        let span = value.span;
        self.value_in(value, src);
        for (index, (variable, declare)) in variables.iter().enumerate() {
            let index = index as u16;
            self.emit(Op::Item { dst, src, index }, span);
            match *variable {
                Variable::Local(slot, class) => self.store(slot, class, dst, span),
                variable if *declare => {
                    let variable = self.variable(variable);
                    self.emit(Op::Declare { src: dst, variable }, span);
                }
                variable => self.write(variable, dst, span),
            }
        }
    }

    fn switch(&mut self, subject: &'a Expr, cases: &'a [Case]) {
        let register = self.temporary();
        self.value_in(subject, register);
        let end = self.label();
        let mut default = end;
        let mut starts = Vec::new();
        for case in cases {
            let start = self.label();
            starts.push(start);
            let Some(value) = &case.value else {
                default = start;
                continue;
            };
            let free = self.free;
            let op = Op::JumpCase {
                value: self.value(value),
                subject: register,
                to: start as u32,
            };
            self.emit(op, value.span);
            self.free = free;
        }
        self.jump(default);
        // The resolver counts no `continue` that ends here.
        self.level(end, end, false, |this| {
            for (case, start) in cases.iter().zip(starts) {
                this.place(start);
                this.block(&case.body);
            }
        });
        self.place(end);
    }
}

/// Whether the values of this many arguments are the first local variables of
/// a method, or of a closure after those that it shares.
pub(crate) fn takes_registers(function: &hir::Function, args: usize, shared: usize) -> bool {
    let params = &function.params;
    let mut in_order = params.iter().enumerate();
    // The first variant takes all parameters.
    params.len() == args
        && matches!(&function.overloads[..], [used, ..] if used.len() == args)
        && in_order.all(|(index, param)| param.slot == shared + index && !param.shared)
        // The last arguments may have to become an array.
        && params.last().is_none_or(|param| param.class.element().is_none())
}

/// The message of an `assert`, unless it is a plain null.
pub(crate) fn message_of(assertion: &Stmt) -> Option<&Expr> {
    match assertion {
        Stmt::Assert { message, .. } => {
            let message = message.as_ref();
            message.filter(|message| !matches!(message.kind, ExprKind::Null))
        }
        _ => None,
    }
}

/// Whether the classes of the arguments are all that matters for a call.
fn is_simple(args: &[Expr]) -> bool {
    is_plain(args) && casts(args).is_empty()
}

fn casts(args: &[Expr]) -> Casts {
    let args = args.iter().enumerate();
    args.filter_map(|(index, arg)| match arg.kind {
        ExprKind::Cast(class, _) | ExprKind::As(class, _) => Some((index, class)),
        _ => None,
    })
    .collect()
}

fn is_plain(args: &[Expr]) -> bool {
    !args
        .iter()
        .any(|arg| matches!(arg.kind, ExprKind::Spread(_)))
}

/// The registers of the object and index of a place.
type Parts = (Register, Register);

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
        | ExprKind::This
        | ExprKind::ThisClosure
        | ExprKind::Outer(_)
        | ExprKind::SuperProperty(_)
        | ExprKind::Closure(_)
        | ExprKind::Read(_) => false,
        ExprKind::Operate(_, left, right)
        | ExprKind::Elvis(left, right)
        | ExprKind::Compare { left, right, .. }
        | ExprKind::And(left, right)
        | ExprKind::Find(left, right)
        | ExprKind::Match(left, right)
        | ExprKind::In(left, right)
        | ExprKind::Or(left, right) => changes_locals(left) || changes_locals(right),
        ExprKind::Not(value)
        | ExprKind::Negate(value)
        | ExprKind::PlusSign(value)
        | ExprKind::BitNot(value)
        | ExprKind::Cast(_, value)
        | ExprKind::Widen(_, value)
        | ExprKind::As(_, value)
        | ExprKind::Unbox { value, .. }
        | ExprKind::InstanceOf(_, value)
        | ExprKind::ImmutableCopy(value)
        | ExprKind::NewArray(_, value)
        | ExprKind::MethodPointer(value, _)
        | ExprKind::Spread(value)
        | ExprKind::Attribute { object: value, .. }
        | ExprKind::Property { object: value, .. } => changes_locals(value),
        ExprKind::Range(range) => changes_locals(&range.from) || changes_locals(&range.to),
        ExprKind::Map(entries) => entries
            .iter()
            .any(|(key, value)| key.as_ref().is_some_and(changes_locals) || changes_locals(value)),
        ExprKind::List(values) | ExprKind::GString { values, .. } => {
            values.iter().any(changes_locals)
        }
        ExprKind::Index { object, index, .. } => changes_locals(object) || changes_locals(index),
        ExprKind::Call { args, .. } | ExprKind::CallSuper(_, args) => {
            args.iter().any(changes_locals)
        }
        ExprKind::CallMethod { object, args, .. } => {
            changes_locals(object) || args.iter().any(changes_locals)
        }
        ExprKind::New { args, outer, .. } => {
            args.iter().any(changes_locals) || outer.as_deref().is_some_and(changes_locals)
        }
        _ => true,
    }
}
