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
    /// Classes declared at the top level.
    pub classes: Vec<Class>,
    /// The names that closures in the statements use.
    pub captured: BTreeSet<String>,
    /// The imports, wherever they are.
    pub imports: Vec<Import>,
    /// The annotations that only change how code is compiled, such as
    /// `@CompileStatic`, wherever they are.
    pub compilation: Vec<TypeRef>,
}

/// A class, interface or enum, or the body of an anonymous class.
#[derive(Debug, Clone, PartialEq)]
pub struct Class {
    pub kind: ClassKind,
    pub modifiers: Modifiers,
    /// The name. An anonymous class has its number in the class around it.
    pub name: String,
    pub name_span: Span,
    /// The type parameters, such as `T extends Number`.
    pub type_params: Vec<TypeParam>,
    /// What follows `extends` in a class.
    pub superclass: Option<TypeRef>,
    /// What follows `implements`, or `extends` in an interface.
    pub interfaces: Vec<TypeRef>,
    pub constants: Vec<EnumConstant>,
    /// Everything else in the body, in the order of the source.
    pub members: Vec<Member>,
    /// The names that the code in the body uses.
    pub names: BTreeSet<String>,
    /// The annotations in front of it, such as `@Canonical`.
    pub annotations: Vec<Annotation>,
    /// What only a record has.
    pub record: Option<Record>,
}

/// The parts of `record Name(components) { Name { ... } }`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Record {
    pub components: Vec<Param>,
    /// The body of the constructor without parameters of its own, and the
    /// names that closures in it use.
    pub compact: Option<(Vec<Stmt>, BTreeSet<String>)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassKind {
    Class,
    Interface,
    Enum,
    Trait,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub visibility: Option<Visibility>,
    pub is_static: bool,
    pub is_final: bool,
    pub is_abstract: bool,
    pub is_default: bool,
    /// Whether `@Override` is there.
    pub overrides: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Public,
    Protected,
    Private,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypeParam {
    pub name: String,
    /// The first type that it has to extend.
    pub bound: Option<TypeRef>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnumConstant {
    pub name: String,
    /// Where the name is.
    pub span: Span,
    /// The arguments for the constructor.
    pub args: Vec<Expr>,
    /// The body, which makes a class of its own.
    pub body: Option<Box<Class>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Member {
    /// A field or property.
    Field {
        /// Its modifiers. It is a property without a visibility.
        modifiers: Modifiers,
        /// The declared type, or `None` for `def`.
        ty: Option<TypeRef>,
        variable: Variable,
    },
    Method(Modifiers, Function),
    /// A constructor. Its name is that of the class.
    Constructor(Modifiers, Function),
    /// `{ ... }` or `static { ... }`
    Initializer {
        /// Whether it runs once for the class.
        is_static: bool,
        body: Vec<Stmt>,
        /// The names that closures in it use.
        captured: BTreeSet<String>,
    },
    Class(Class),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Function {
    /// Whether a method of the script is private. Those of classes have
    /// [`Modifiers`].
    pub is_private: bool,
    pub name: String,
    pub name_span: Span,
    pub params: Vec<Param>,
    /// The declared type, or `None` for `def`.
    pub return_type: Option<TypeRef>,
    pub type_params: Vec<TypeParam>,
    /// What follows `throws`.
    pub throws: Vec<TypeRef>,
    /// The statements of the body, or `None` for an abstract method.
    pub body: Option<Vec<Stmt>>,
    /// The names that closures in the method use.
    pub captured: BTreeSet<String>,
}

/// A closure or lambda expression.
#[derive(Debug, Clone, PartialEq)]
pub struct Closure {
    /// The parameters, or `None` if there is only the implicit `it`.
    pub params: Option<Vec<Param>>,
    pub body: Vec<Stmt>,
    /// The names that the closure uses or declares, with those of `captured`.
    pub names: BTreeSet<String>,
    /// The names that closures inside of this one use.
    pub captured: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub ty: Option<TypeRef>,
    pub is_final: bool,
    pub name: String,
    /// Where the name is.
    pub span: Span,
    pub default: Option<Expr>,
}

/// An import such as `import java.util.regex.*` or `import a.B as C`.
#[derive(Debug, Clone, PartialEq)]
pub struct Import {
    /// The full name, which ends in `.*` for a whole package or all static
    /// members of a class.
    pub name: String,
    /// Whether it is for static members.
    pub is_static: bool,
    /// The name after `as`.
    pub alias: Option<String>,
    pub span: Span,
}

/// An annotation such as `@ToString(includeNames = true)`.
#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    /// Its name.
    pub ty: TypeRef,
    pub args: Vec<(String, Expr)>,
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

#[derive(Debug, Clone, PartialEq)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StmtKind {
    Expr(Expr),
    /// `def a = 1, b`
    Declare(Declaration),
    /// `@Field def a = 1, b` at the top level.
    Field {
        annotation: TypeRef,
        is_static: bool,
        declaration: Declaration,
    },
    /// `def (a, b) = value`. No parameter has a default value.
    DeclareMany {
        variables: Vec<Param>,
        /// The list with their values.
        value: Expr,
    },
    /// `(a, b) = value`
    AssignMany {
        targets: Vec<Expr>,
        /// The list with their new values.
        value: Expr,
    },
    /// `{ ... }`
    Block(Vec<Stmt>),
    /// `if (condition) then else otherwise`
    If {
        condition: Expr,
        then: Box<Stmt>,
        otherwise: Option<Box<Stmt>>,
    },
    /// `while (condition) body`
    While {
        condition: Expr,
        body: Box<Stmt>,
    },
    /// `do body while (condition)`
    DoWhile {
        body: Box<Stmt>,
        condition: Expr,
    },
    /// `for (init; condition; update) body`
    For {
        init: Vec<Stmt>,
        condition: Option<Expr>,
        update: Vec<Expr>,
        body: Box<Stmt>,
    },
    /// `for (ty name in iterable) body`
    ForIn {
        ty: Option<TypeRef>,
        /// The loop variable.
        name: String,
        name_span: Span,
        iterable: Expr,
        body: Box<Stmt>,
    },
    /// `switch (subject) { ... }`. After an arrow, the body ends with a jump.
    Switch {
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
        condition: Expr,
        message: Option<Expr>,
        /// The source from `assert` to the end of the statement.
        text: String,
    },
    /// `try (resources) { ... } catch (Type name) { ... } finally { ... }`
    Try {
        resources: Vec<Stmt>,
        body: Vec<Stmt>,
        catches: Vec<Catch>,
        finally: Option<Vec<Stmt>>,
    },
    /// `throw value`
    Throw(Expr),
    /// `yield value`, the result of the closest [`ExprKind::Switch`]
    Yield(Expr),
    /// `;`
    Empty,
}

/// A `catch` block.
#[derive(Debug, Clone, PartialEq)]
pub struct Catch {
    /// The exceptions that it handles. No type means `Exception`.
    pub types: Vec<TypeRef>,
    /// The variable with the exception.
    pub name: String,
    /// Where the variable is.
    pub span: Span,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Declaration {
    /// The declared type, or `None` for `def`.
    pub ty: Option<TypeRef>,
    pub is_final: bool,
    pub variables: Vec<Variable>,
}

/// One variable of a [`Declaration`].
#[derive(Debug, Clone, PartialEq)]
pub struct Variable {
    pub name: String,
    /// Where the name is.
    pub span: Span,
    pub value: Option<Expr>,
}

/// One `case` or `default` of a switch.
#[derive(Debug, Clone, PartialEq)]
pub struct Case {
    /// The value to match, or `None` for `default`.
    pub value: Option<Expr>,
    /// The statements up to the next label.
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    Literal(Literal),
    /// `"text ${value} text"`. There is one more text than there are values.
    GString {
        texts: Vec<String>,
        values: Vec<Expr>,
    },
    /// A variable or class name.
    Name(String),
    /// `object.name`
    Property {
        object: Box<Expr>,
        name: String,
        access: Access,
    },
    /// `object[index]`
    Index {
        object: Box<Expr>,
        /// The index. Several indexes are a list.
        index: Box<Expr>,
        /// Whether `?[` was used.
        safe: bool,
    },
    /// `target.name(args)` or `name(args)`
    Call {
        target: Option<Box<Expr>>,
        name: String,
        /// The arguments. Named arguments are a map in front of the others.
        args: Vec<Expr>,
        access: Access,
    },
    /// `value(args)`
    CallValue {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    /// `target."$name"`, `target.(name)`, or a call of a method with such a
    /// name.
    Computed {
        /// The object. Only calls can be without one.
        target: Option<Box<Expr>>,
        name: Box<Expr>,
        /// The arguments of a call.
        args: Option<Vec<Expr>>,
        access: Access,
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
    /// The immutable copy of a list or map that an `@Immutable` class keeps.
    ImmutableCopy(Box<Expr>),
    /// What `a.equals(b)` returns in Java. Only the members of records have it.
    JavaEquals(Box<Expr>, Box<Expr>),
    This,
    /// `super`, which is only allowed in front of a member.
    Super,
    /// `Outer.this`
    OuterThis(TypeRef),
    /// `object.@name`
    Attribute {
        object: Box<Expr>,
        name: String,
        access: Access,
    },
    /// `new Type(args)`, or `new Type(args) { ... }`
    New {
        ty: TypeRef,
        /// The arguments. Named arguments are a map in front of the others.
        args: Vec<Expr>,
        /// The body of an anonymous class.
        body: Option<Box<Class>>,
    },
    /// `new Type[size]`
    NewArray {
        ty: TypeRef,
        /// The sizes that are given, from the outside in.
        sizes: Vec<Expr>,
    },
    /// `this(args)` and `super(args)` in a constructor
    CallConstructor {
        is_super: bool,
        args: Vec<Expr>,
    },
    Unary(UnaryOp, Box<Expr>),
    /// An operator between two operands that evaluates both.
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    /// `a && b`
    And(Box<Expr>, Box<Expr>),
    /// `a || b`
    Or(Box<Expr>, Box<Expr>),
    /// `switch (subject) { ... }` as a value. No body goes on after its end.
    Switch {
        subject: Box<Expr>,
        /// The cases in order. Only the last one may be the default.
        cases: Vec<Case>,
    },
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
    /// `target ?= value`
    ElvisAssign(Box<Expr>, Box<Expr>),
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
        value: Box<Expr>,
        ty: TypeRef,
        /// Whether `!instanceof` was used.
        negated: bool,
    },
    /// `from..to`
    Range {
        from: Box<Expr>,
        to: Box<Expr>,
        /// Whether the first bound is left out (`<..`).
        exclude_from: bool,
        /// Whether the second bound is left out (`..<`).
        exclude_to: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// `.`
    Plain,
    /// `?.`
    Safe,
    /// `*.`
    Spread,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MapEntry {
    /// `key: value`. A name as the key is a string.
    Pair(Expr, Expr),
    /// `*: map`
    Spread(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Literal {
    Null,
    /// `true` or `false`
    Boolean(bool),
    Integer(i32),
    Long(i64),
    /// A `BigInteger`, in decimal digits with an optional sign.
    BigInteger(String),
    /// A `BigDecimal`, as written but without underscores.
    BigDecimal(String),
    Float(f32),
    Double(f64),
    String(String),
}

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
