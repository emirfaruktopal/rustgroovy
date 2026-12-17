//! The syntax tree.
//!
//! It mirrors the source: names are not resolved and nothing is simplified.

use std::collections::BTreeSet;

use rustgroovy_diagnostics::Span;

/// A whole source file.
#[derive(Debug, Clone, PartialEq)]
pub struct Script {
    /// Top-level statements in source order.
    pub statements: Vec<Stmt>,
    /// Methods declared at the top level.
    pub functions: Vec<Function>,
    /// The names that closures in the statements use.
    pub captured: BTreeSet<String>,
}

/// A method declared in a script.
#[derive(Debug, Clone, PartialEq)]
pub struct Function {
    /// The method's name.
    pub name: String,
    /// Where the name is.
    pub name_span: Span,
    /// Parameters in order.
    pub params: Vec<Param>,
    /// The declared type, or `None` for `def`.
    pub return_type: Option<TypeRef>,
    /// The statements of the body.
    pub body: Vec<Stmt>,
    /// The names that closures in the method use.
    pub captured: BTreeSet<String>,
}

/// A closure or lambda expression.
#[derive(Debug, Clone, PartialEq)]
pub struct Closure {
    /// The parameters, or `None` if there is only the implicit `it`.
    pub params: Option<Vec<Param>>,
    /// The statements of the body.
    pub body: Vec<Stmt>,
    /// The names that the closure uses or declares, with those of `captured`.
    pub names: BTreeSet<String>,
    /// The names that closures inside of this one use.
    pub captured: BTreeSet<String>,
}

/// A method parameter.
#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    /// The declared type, if there is one.
    pub ty: Option<TypeRef>,
    /// Whether it cannot be assigned.
    pub is_final: bool,
    /// The parameter's name.
    pub name: String,
    /// Where the name is.
    pub span: Span,
    /// The value used when the argument is left out.
    pub default: Option<Expr>,
}

/// A type as written, such as `int` or `java.math.BigDecimal`. Type arguments
/// are left out because they have no effect.
#[derive(Debug, Clone, PartialEq)]
pub struct TypeRef {
    /// The name, with dots if it is qualified.
    pub name: String,
    /// Where the name is.
    pub span: Span,
}

/// A statement.
#[derive(Debug, Clone, PartialEq)]
pub struct Stmt {
    /// What the statement is.
    pub kind: StmtKind,
    /// Where it is.
    pub span: Span,
}

/// The kinds of statements.
#[derive(Debug, Clone, PartialEq)]
pub enum StmtKind {
    /// An expression used as a statement.
    Expr(Expr),
    /// `def a = 1, b`
    Declare(Declaration),
    /// `def (a, b) = value`. No parameter has a default value.
    DeclareMany {
        /// The variables.
        variables: Vec<Param>,
        /// The list with their values.
        value: Expr,
    },
    /// `(a, b) = value`
    AssignMany {
        /// The variables.
        targets: Vec<Expr>,
        /// The list with their new values.
        value: Expr,
    },
    /// `{ ... }`
    Block(Vec<Stmt>),
    /// `if (condition) then else otherwise`
    If {
        /// The condition.
        condition: Expr,
        /// Runs when the condition holds.
        then: Box<Stmt>,
        /// Runs when it does not.
        otherwise: Option<Box<Stmt>>,
    },
    /// `while (condition) body`
    While {
        /// Checked before each round.
        condition: Expr,
        /// The loop body.
        body: Box<Stmt>,
    },
    /// `do body while (condition)`
    DoWhile {
        /// The loop body.
        body: Box<Stmt>,
        /// Checked after each round.
        condition: Expr,
    },
    /// `for (init; condition; update) body`
    For {
        /// Runs once before the loop.
        init: Vec<Stmt>,
        /// Checked before each round, if present.
        condition: Option<Expr>,
        /// Runs after each round.
        update: Vec<Expr>,
        /// The loop body.
        body: Box<Stmt>,
    },
    /// `for (ty name in iterable) body`
    ForIn {
        /// The declared type of the loop variable.
        ty: Option<TypeRef>,
        /// The loop variable.
        name: String,
        /// Where the loop variable is.
        name_span: Span,
        /// What to loop over.
        iterable: Expr,
        /// The loop body.
        body: Box<Stmt>,
    },
    /// `switch (subject) { ... }` with colons
    Switch {
        /// The value to match.
        subject: Expr,
        /// The cases in order. Only the last one may be the default.
        cases: Vec<Case>,
    },
    /// `label: statement`
    Labeled(String, Box<Stmt>),
    /// `break` with an optional label
    Break(Option<String>),
    /// `continue` with an optional label
    Continue(Option<String>),
    /// `return` with an optional value
    Return(Option<Expr>),
    /// `assert condition : message`
    Assert {
        /// The condition.
        condition: Expr,
        /// The message, if there is one.
        message: Option<Expr>,
    },
    /// `;`
    Empty,
}

/// A variable declaration.
#[derive(Debug, Clone, PartialEq)]
pub struct Declaration {
    /// The declared type, or `None` for `def`.
    pub ty: Option<TypeRef>,
    /// Whether the variables cannot be reassigned.
    pub is_final: bool,
    /// The variables in order.
    pub variables: Vec<Variable>,
}

/// One variable of a [`Declaration`].
#[derive(Debug, Clone, PartialEq)]
pub struct Variable {
    /// The variable's name.
    pub name: String,
    /// Where the name is.
    pub span: Span,
    /// The initial value.
    pub value: Option<Expr>,
}

/// One `case` or `default` of a switch statement.
#[derive(Debug, Clone, PartialEq)]
pub struct Case {
    /// The value to match, or `None` for `default`.
    pub value: Option<Expr>,
    /// The statements up to the next label.
    pub body: Vec<Stmt>,
}

/// An expression.
#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    /// What the expression is.
    pub kind: ExprKind,
    /// Where it is.
    pub span: Span,
}

/// The kinds of expressions.
#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    /// A literal value.
    Literal(Literal),
    /// `"text ${value} text"`. There is one more text than there are values.
    GString {
        /// The literal parts.
        texts: Vec<String>,
        /// The embedded expressions.
        values: Vec<Expr>,
    },
    /// A variable or class name.
    Name(String),
    /// `object.name`
    Property {
        /// The object.
        object: Box<Expr>,
        /// The property's name.
        name: String,
        /// Which operator was used.
        access: Access,
    },
    /// `object[index]`
    Index {
        /// The object.
        object: Box<Expr>,
        /// The index. Several indexes are a list.
        index: Box<Expr>,
        /// Whether `?[` was used.
        safe: bool,
    },
    /// `target.name(args)` or `name(args)`
    Call {
        /// The receiver, if one is given.
        target: Option<Box<Expr>>,
        /// The method's name.
        name: String,
        /// The arguments. Named arguments are a map in front of the others.
        args: Vec<Expr>,
        /// Which operator was used.
        access: Access,
    },
    /// `value(args)`
    CallValue {
        /// What is called.
        callee: Box<Expr>,
        /// The arguments.
        args: Vec<Expr>,
    },
    /// `object.&name` or `object::name`
    MethodPointer(Box<Expr>, String),
    /// `[a, b]`
    List(Vec<Expr>),
    /// `[a: 1, b: 2]`
    Map(Vec<MapEntry>),
    /// `*value` in a list or in arguments.
    Spread(Box<Expr>),
    /// `{ ... }` or `x -> ...`
    Closure(Closure),
    /// `this`
    This,
    /// An operator before its operand.
    Unary(UnaryOp, Box<Expr>),
    /// An operator between two operands that evaluates both.
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    /// `a && b`
    And(Box<Expr>, Box<Expr>),
    /// `a || b`
    Or(Box<Expr>, Box<Expr>),
    /// `condition ? then : otherwise`
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
    /// `value ?: otherwise`
    Elvis(Box<Expr>, Box<Expr>),
    /// `target = value`, or `target op= value`
    Assign {
        /// The operator of a compound assignment.
        op: Option<BinaryOp>,
        /// A name, property or index expression.
        target: Box<Expr>,
        /// The new value or the right operand.
        value: Box<Expr>,
    },
    /// `++` and `--`
    Step {
        /// Whether the operator comes first, so the new value is the result.
        prefix: bool,
        /// Whether it is `++`.
        increment: bool,
        /// A name, property or index expression.
        target: Box<Expr>,
    },
    /// `(Type) value`
    Cast(TypeRef, Box<Expr>),
    /// `value as Type`
    As(Box<Expr>, TypeRef),
    /// `value instanceof Type`
    InstanceOf {
        /// The value.
        value: Box<Expr>,
        /// The type.
        ty: TypeRef,
        /// Whether `!instanceof` was used.
        negated: bool,
    },
    /// `from..to`
    Range {
        /// The first bound.
        from: Box<Expr>,
        /// The second bound.
        to: Box<Expr>,
        /// Whether the first bound is left out (`<..`).
        exclude_from: bool,
        /// Whether the second bound is left out (`..<`).
        exclude_to: bool,
    },
}

/// How a member of an object is accessed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// `.`
    Plain,
    /// `?.`
    Safe,
    /// `*.`
    Spread,
}

/// A part of a map literal.
#[derive(Debug, Clone, PartialEq)]
pub enum MapEntry {
    /// `key: value`. A name as the key is a string.
    Pair(Expr, Expr),
    /// `*: map`
    Spread(Expr),
}

/// A literal value.
#[derive(Debug, Clone, PartialEq)]
pub enum Literal {
    /// `null`
    Null,
    /// `true` or `false`
    Boolean(bool),
    /// An `Integer`.
    Integer(i32),
    /// A `Long`.
    Long(i64),
    /// A `BigInteger`, in decimal digits with an optional sign.
    BigInteger(String),
    /// A `BigDecimal`, as written but without underscores.
    BigDecimal(String),
    /// A `Float`.
    Float(f32),
    /// A `Double`.
    Double(f64),
    /// A `String`.
    String(String),
}

/// Operators before their operand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    /// `!`
    Not,
    /// `-`
    Minus,
    /// `+`
    Plus,
    /// `~`
    BitNot,
}

/// Operators that evaluate both operands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs, reason = "the names say it all")]
pub enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Power,
    ShiftLeft,
    ShiftRight,
    ShiftRightUnsigned,
    BitAnd,
    BitOr,
    BitXor,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Compare,
    In,
    NotIn,
    /// `=~`
    Find,
    /// `==~`
    Match,
}
