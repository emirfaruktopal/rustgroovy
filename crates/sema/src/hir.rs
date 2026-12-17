//! The tree that the interpreter runs.
//!
//! Variables are numbers here, types are classes, and everything that needs no
//! separate treatment at run time is expressed with something else.

use std::rc::Rc;

use rustgroovy_ast::Literal;
use rustgroovy_diagnostics::Span;
use rustgroovy_runtime::{Class, Operator, Text};

/// A whole script.
#[derive(Debug, Clone)]
pub struct Program {
    /// Literals that live on the heap. Each is created once.
    pub constants: Vec<Literal>,
    /// The names of the variables that all methods share.
    pub globals: Vec<String>,
    /// The methods of the script.
    pub functions: Vec<Function>,
    /// The statements outside of methods.
    pub main: Body,
}

/// Code with its own local variables.
#[derive(Debug, Clone)]
pub struct Body {
    /// The number of local variables, parameters included.
    pub slots: usize,
    /// The statements.
    pub statements: Vec<Stmt>,
}

/// A method of the script.
#[derive(Debug, Clone)]
pub struct Function {
    /// The method's name.
    pub name: String,
    /// The parameters. They are in the first local variables.
    pub params: Vec<Param>,
    /// The parameters that receive the arguments, for each number of arguments
    /// that the method accepts.
    pub overloads: Vec<Vec<usize>>,
    /// What the method returns.
    pub returns: Returns,
    /// The code. A last expression is already a [`Stmt::Return`].
    pub body: Body,
}

/// What a method returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Returns {
    /// Always `null`.
    Void,
    /// A value converted to this class.
    Value(Class),
}

/// A parameter of a method.
#[derive(Debug, Clone)]
pub struct Param {
    /// The type, `Object` if none is given.
    pub class: Class,
    /// The value when the argument is left out. It can use the parameters
    /// before it.
    pub default: Option<Expr>,
}

/// A statement.
#[derive(Debug, Clone)]
pub enum Stmt {
    /// An expression whose value is not used.
    Expr(Expr),
    /// Several statements.
    Block(Vec<Stmt>),
    /// `if`
    If {
        /// The condition.
        condition: Expr,
        /// Runs when the condition holds.
        then: Vec<Stmt>,
        /// Runs when it does not.
        otherwise: Vec<Stmt>,
    },
    /// Every kind of loop except `for (x in y)`.
    Loop {
        /// Checked before each round.
        before: Option<Expr>,
        /// The loop body.
        body: Vec<Stmt>,
        /// Run after each round, also after `continue`.
        update: Vec<Expr>,
        /// Checked after each round.
        after: Option<Expr>,
    },
    /// `for (x in y)`
    ForIn {
        /// The local variable that receives each item.
        slot: usize,
        /// The type of the variable.
        class: Class,
        /// What to loop over.
        items: Items,
        /// The loop body.
        body: Vec<Stmt>,
    },
    /// `switch`
    Switch {
        /// The value to match.
        subject: Expr,
        /// The cases in order.
        cases: Vec<Case>,
    },
    /// Leaves the loop or switch this many levels out, where 0 is the closest.
    Break(usize),
    /// Goes on with the next round of the loop this many levels out. Switches
    /// count as levels too.
    Continue(usize),
    /// `return`
    Return(Option<Expr>),
    /// `assert`
    Assert {
        /// The condition.
        condition: Expr,
        /// The message.
        message: Option<Expr>,
    },
}

/// What a `for` loop runs over.
#[derive(Debug, Clone)]
pub enum Items {
    /// The items of a value.
    Value(Expr),
    /// A range written in the loop itself.
    Range(Range),
}

/// `from..to`
#[derive(Debug, Clone)]
pub struct Range {
    /// The first bound.
    pub from: Expr,
    /// The second bound.
    pub to: Expr,
    /// Whether the first bound is left out.
    pub exclude_from: bool,
    /// Whether the second bound is left out.
    pub exclude_to: bool,
}

/// One `case` or `default`.
#[derive(Debug, Clone)]
pub struct Case {
    /// The value to match, or `None` for `default`.
    pub value: Option<Expr>,
    /// The statements up to the next case.
    pub body: Vec<Stmt>,
}

/// An expression.
#[derive(Debug, Clone)]
pub struct Expr {
    /// What the expression is.
    pub kind: ExprKind,
    /// Where it is, for error messages.
    pub span: Span,
}

/// A variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variable {
    /// A local variable. Assigned values are converted to the class.
    Local(usize, Class),
    /// A variable that all methods share. It may not exist yet.
    Global(usize),
}

/// The kinds of expressions.
#[derive(Debug, Clone)]
pub enum ExprKind {
    /// `null`
    Null,
    /// `true` and `false`
    Boolean(bool),
    /// An `Integer`.
    Integer(i32),
    /// A `Long`.
    Long(i64),
    /// A `Float`.
    Float(f32),
    /// A `Double`.
    Double(f64),
    /// An index into [`Program::constants`].
    Constant(usize),
    /// A class as a value.
    Class(Class),
    /// `"text ${value} text"`
    GString {
        /// The literal parts.
        texts: Rc<[Text]>,
        /// The embedded expressions.
        values: Vec<Expr>,
    },
    /// The value of a variable.
    Read(Variable),
    /// `variable = value`. The result is the value before its conversion.
    Assign(Variable, Box<Expr>),
    /// `def variable = value`. The result is the converted value.
    Declare(Variable, Option<Box<Expr>>),
    /// `variable op= value`
    Update(Variable, Operator, Box<Expr>),
    /// `variable++` and the like.
    Step {
        /// The variable.
        variable: Variable,
        /// Whether the new value is the result.
        prefix: bool,
        /// Whether it is `++`.
        increment: bool,
    },
    /// `object.name`
    Property {
        /// The object.
        object: Box<Expr>,
        /// The property's name.
        name: String,
        /// Whether a null object gives null.
        safe: bool,
    },
    /// `object.name = value`
    SetProperty {
        /// The object.
        object: Box<Expr>,
        /// The property's name.
        name: String,
        /// The new value.
        value: Box<Expr>,
    },
    /// `object[index]`
    Index(Box<Expr>, Box<Expr>),
    /// `object[from..to]`
    Slice(Box<Expr>, Box<Range>),
    /// `name(args)`
    Call {
        /// The method's name.
        name: String,
        /// The methods of the script with this name, as indexes.
        functions: Vec<usize>,
        /// The arguments.
        args: Vec<Expr>,
    },
    /// `object.name(args)`
    CallMethod {
        /// The object.
        object: Box<Expr>,
        /// The method's name.
        name: String,
        /// The arguments.
        args: Vec<Expr>,
        /// Whether a null object gives null.
        safe: bool,
    },
    /// An operator that calls a method.
    Operate(Operator, Box<Expr>, Box<Expr>),
    /// A comparison.
    Compare {
        /// The comparison.
        op: Comparison,
        /// The left operand.
        left: Box<Expr>,
        /// The right operand.
        right: Box<Expr>,
        /// Whether both are primitive numbers of which one is a fraction. Then
        /// NaN and -0.0 compare as in Java instead of as objects.
        primitive: bool,
    },
    /// `left in right`
    In(Box<Expr>, Box<Expr>),
    /// `!value`
    Not(Box<Expr>),
    /// `-value`
    Negate(Box<Expr>),
    /// `+value`
    PlusSign(Box<Expr>),
    /// `~value`
    BitNot(Box<Expr>),
    /// `left && right`
    And(Box<Expr>, Box<Expr>),
    /// `left || right`
    Or(Box<Expr>, Box<Expr>),
    /// `condition ? then : otherwise`
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
    /// `value ?: otherwise`
    Elvis(Box<Expr>, Box<Expr>),
    /// `(class) value`
    Cast(Class, Box<Expr>),
    /// Like `Cast`, for the results of a conditional expression that Groovy
    /// converts to a common type.
    Widen(Class, Box<Expr>),
    /// `value as class`
    As(Class, Box<Expr>),
    /// A value of the class that belongs to a primitive type, where Groovy
    /// converts it to that type with Java's own method. Null is an error.
    Unbox {
        /// The primitive type.
        class: Class,
        /// The value.
        value: Box<Expr>,
        /// The variable that is read, for the message.
        name: Option<String>,
    },
    /// `value instanceof class`
    InstanceOf(Class, Box<Expr>),
}

/// Operators that compare.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs, reason = "the names say it all")]
pub enum Comparison {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    /// `<=>`
    Order,
}
