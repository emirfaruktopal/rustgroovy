//! The tree that the interpreter runs.
//!
//! Variables are numbers here, types are classes, and everything that needs no
//! separate treatment at run time is expressed with something else.

use std::rc::Rc;

use rustgroovy_ast::{Access, Literal, Visibility};
use rustgroovy_diagnostics::Span;
use rustgroovy_runtime::{Class, Operator, Text};

/// A whole script.
#[derive(Debug, Clone, Default)]
pub struct Program {
    /// Literals that live on the heap. Each is created once.
    pub constants: Vec<Literal>,
    /// The names of the variables that all methods share.
    pub globals: Vec<String>,
    /// Those of them that are declared with `@Field`.
    pub fields: Vec<ScriptField>,
    /// Gives the fields their first values, before the statements run.
    pub initializer: Body,
    /// The methods of the script.
    pub functions: Vec<Function>,
    /// The closures of the script.
    pub closures: Vec<Closure>,
    /// The classes of the script. Their number is [`Class::index`].
    pub classes: Vec<ClassCode>,
    /// The statements outside of methods.
    pub main: Body,
    /// How many bodies there are.
    pub bodies: usize,
    /// The number of local variables that stay when the statements are done, if
    /// more code can follow. Methods are then looked up when they are called.
    pub kept: Option<usize>,
}

impl Program {
    /// Gives every body its number.
    pub(crate) fn number_bodies(&mut self) {
        let mut next = 0;
        for function in &mut self.functions {
            function.number_bodies(&mut next);
        }
        for closure in &mut self.closures {
            closure.function.number_bodies(&mut next);
        }
        for class in &mut self.classes {
            for method in &mut class.methods {
                method.function.number_bodies(&mut next);
            }
            for constructor in &mut class.constructors {
                constructor.function.number_bodies(&mut next);
            }
            class.initializer.set_number(&mut next);
            class.static_initializer.set_number(&mut next);
        }
        self.initializer.set_number(&mut next);
        self.main.set_number(&mut next);
        self.bodies = next;
    }
}

/// A variable with `@Field`.
#[derive(Debug, Clone)]
pub struct ScriptField {
    /// Its number among the variables that all methods share.
    pub global: usize,
    /// The class of its values, which is never a primitive type.
    pub class: Class,
    /// Whether it cannot be assigned again.
    pub is_final: bool,
    /// Whether it is static.
    pub is_static: bool,
}

/// Code with its own local variables.
#[derive(Debug, Clone, Default)]
pub struct Body {
    /// Its number among all bodies of the program.
    pub number: usize,
    /// The number of local variables, parameters included.
    pub slots: usize,
    /// The statements.
    pub statements: Vec<Stmt>,
}

impl Body {
    fn set_number(&mut self, next: &mut usize) {
        self.number = *next;
        *next += 1;
    }
}

/// What a class of the script consists of.
#[derive(Debug, Clone)]
pub struct ClassCode {
    /// The class.
    pub class: Class,
    /// The class around it.
    pub outer: Option<usize>,
    /// Whether the class has no name.
    pub is_anonymous: bool,
    /// The local variables of the code around an anonymous class that it
    /// shares. They become the first local variables of all its code.
    pub captures: Vec<usize>,
    /// The fields of an object, starting with those of the superclass.
    pub fields: Vec<Field>,
    /// The static fields that this class declares.
    pub statics: Vec<Field>,
    /// The methods that this class declares, also those that a property makes.
    pub methods: Vec<Method>,
    /// The constructors. Each starts with a call of another one.
    pub constructors: Vec<Constructor>,
    /// Gives the fields of this class their first values.
    pub initializer: Body,
    /// Runs when the class is used for the first time.
    pub static_initializer: Body,
    /// The static fields with the constants of an enum.
    pub constants: usize,
}

/// A field of a class.
#[derive(Debug, Clone)]
pub struct Field {
    /// Its name.
    pub name: String,
    /// The declared type.
    pub class: Class,
    /// The class that declares it, or `None` for a class of a library.
    pub owner: Option<usize>,
    /// Who can use it.
    pub visibility: Visibility,
    /// Whether it cannot be assigned again.
    pub is_final: bool,
    /// Whether it holds a property, so that subclasses can use its name.
    pub is_property: bool,
    /// Whether it comes from a trait.
    pub is_from_trait: bool,
}

/// The name of the field with the object around an object of an inner class.
pub const OUTER_FIELD: &str = "this$0";

/// A method of a class.
#[derive(Debug, Clone)]
pub struct Method {
    /// Its name, parameters and code.
    pub function: Function,
    /// Who can use it.
    pub visibility: Visibility,
    /// Whether it belongs to the class instead of its objects.
    pub is_static: bool,
    /// Whether subclasses cannot replace it.
    pub is_final: bool,
    /// What it does.
    pub action: Action,
}

/// What a method does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Runs its code.
    Run,
    /// Nothing, because subclasses have to say it.
    Abstract,
    /// Reads the field with this number, which is static if the method is.
    Get(usize),
    /// Writes the field with this number.
    Set(usize),
}

/// A constructor of a class.
#[derive(Debug, Clone)]
pub struct Constructor {
    /// Its parameters and code.
    pub function: Function,
}

/// A method of the script.
#[derive(Debug, Clone)]
pub struct Function {
    /// The class whose code this is, or `None` for the script.
    pub class: Option<usize>,
    /// The method's name.
    pub name: String,
    /// The parameters.
    pub params: Vec<Param>,
    /// The parameters that receive the arguments, for each number of arguments
    /// that the method accepts.
    pub overloads: Vec<Vec<usize>>,
    /// What the method returns.
    pub returns: Returns,
    /// The code. A last expression is already a [`Stmt::Return`].
    pub body: Body,
}

impl Function {
    fn number_bodies(&mut self, next: &mut usize) {
        for default in self.params.iter_mut().filter_map(|p| p.default.as_mut()) {
            default.body.slots = self.body.slots;
            default.body.set_number(next);
        }
        self.body.set_number(next);
    }
}

/// The code of a closure.
#[derive(Debug, Clone)]
pub struct Closure {
    /// What its class is called.
    pub class: String,
    /// The local variables of the code around it that it shares. They become
    /// its first local variables.
    pub captures: Vec<usize>,
    /// The code. The parameters follow the shared variables.
    pub function: Function,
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
    /// The local variable.
    pub slot: usize,
    /// Whether closures share the variable.
    pub shared: bool,
    /// The type, `Object` if none is given.
    pub class: Class,
    /// The value when the argument is left out. It can use the parameters
    /// before it.
    pub default: Option<Default>,
}

/// The default value of a parameter.
#[derive(Debug, Clone)]
pub struct Default {
    /// Returns the value. Its variables are those of the method.
    pub body: Body,
    /// The slots of the parameters that it uses, in the order of their first uses.
    pub uses: Vec<usize>,
}

/// A statement.
#[derive(Debug, Clone)]
pub enum Stmt {
    /// An expression whose value is not used.
    Expr(Expr),
    /// `def (a, b) = value` and `(a, b) = value`
    AssignMany {
        /// The variables and whether they are declared here.
        variables: Vec<(Variable, bool)>,
        /// The list with the values.
        value: Expr,
    },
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
        /// Whether closures share the variable, each round with a new one.
        shared: bool,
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
    /// Leaves the switch this many levels out, which is that of the closest
    /// [`ExprKind::Switch`], with its value.
    Yield(usize, Expr),
    /// Goes on with the next round of the loop this many levels out. Switches
    /// count as levels too.
    Continue(usize),
    /// `return`
    Return(Option<Expr>),
    /// `try`
    Try {
        /// The statements that can fail.
        body: Vec<Stmt>,
        /// The handlers in order.
        catches: Vec<Catch>,
        /// Runs at the end in any case.
        finally: Vec<Stmt>,
    },
    /// `try (resource) { ... }` with a single resource and nothing else.
    With {
        /// The variable with the resource.
        resource: Variable,
        /// Declares the variable.
        declaration: Expr,
        /// The statements before the resource is closed.
        body: Vec<Stmt>,
    },
    /// `throw`
    Throw(Expr),
    /// `assert`
    Assert {
        /// The condition.
        condition: Expr,
        /// The message.
        message: Option<Expr>,
        /// The first line of the message if the condition fails, or the
        /// condition as Groovy writes it if there is a message. For others,
        /// the feature that is missing.
        text: std::result::Result<String, &'static str>,
        /// The names whose values follow after a message.
        values: Vec<(String, Expr)>,
    },
}

/// A `catch` block.
#[derive(Debug, Clone)]
pub struct Catch {
    /// The exceptions that it handles.
    pub classes: Vec<Class>,
    /// The local variable with the exception.
    pub slot: usize,
    /// Whether closures share the variable.
    pub shared: bool,
    /// The statements.
    pub body: Vec<Stmt>,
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
    /// A local variable that closures share. The slot refers to it.
    Shared(usize, Class),
    /// A variable that all methods share, or in a closure whatever its owner
    /// or delegate has with this name. It may not exist yet.
    Global(usize),
    /// A field of `this`.
    Field(usize, Class),
    /// A static field: the number of the class, and that of the field.
    Static(usize, usize, Class),
}

impl Variable {
    /// The declared type of a local variable.
    pub fn class(self) -> Option<Class> {
        match self {
            Self::Local(_, class) | Self::Shared(_, class) => Some(class),
            _ => None,
        }
    }
}

/// A property or item that an operator changes.
#[derive(Debug, Clone)]
pub enum Place {
    /// `object.name`
    Property(Expr, String),
    /// `object."$name"`
    Computed(Expr, Expr),
    /// `object[index]`
    Index(Expr, Expr),
}

/// A use of a member whose name is only known when the script runs.
#[derive(Debug, Clone)]
pub struct Computed {
    /// The object, or `None` for a call without one.
    pub object: Option<Expr>,
    /// The name.
    pub name: Expr,
    /// The arguments of a call.
    pub args: Option<Vec<Expr>>,
    /// Which operator was used.
    pub access: Access,
}

/// A call of the only abstract method of an interface.
#[derive(Debug, Clone)]
pub struct FunctionalCall {
    /// The object.
    pub object: Expr,
    /// The method's name.
    pub name: String,
    /// The parameters of the method, which the arguments are converted to.
    pub params: Vec<Class>,
    /// The arguments.
    pub args: Vec<Expr>,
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
    /// `place op= value`
    UpdatePlace(Box<Place>, Operator, Box<Expr>),
    /// `object[index] ?= value`
    ElvisPlace(Box<Place>, Box<Expr>),
    /// `place++` and the like.
    StepPlace {
        /// What changes.
        place: Box<Place>,
        /// Whether the new value is the result.
        prefix: bool,
        /// Whether it is `++`.
        increment: bool,
    },
    /// `[a, b]`
    List(Vec<Expr>),
    /// `[a: 1, *: b]`. An entry without a key is a map whose entries are added.
    Map(Vec<(Option<Expr>, Expr)>),
    /// `*value` in a list or in arguments.
    Spread(Box<Expr>),
    /// `from..to`
    Range(Box<Range>),
    /// A closure, as an index into [`Program::closures`].
    Closure(usize),
    /// The value that these statements give with [`Stmt::Yield`].
    Switch(Vec<Stmt>),
    /// The immutable copy of a list or map that an `@Immutable` class keeps.
    ImmutableCopy(Box<Expr>),
    /// What `a.equals(b)` returns in Java.
    JavaEquals(Box<Expr>, Box<Expr>),
    /// `this`
    This,
    /// The closest object around `this`, itself included, that has this class.
    Outer(Class),
    /// `super.name`
    SuperProperty(String),
    /// `super.name(args)`
    CallSuper(String, Vec<Expr>),
    /// `object.@name`
    Attribute {
        /// The object.
        object: Box<Expr>,
        /// The field's name.
        name: String,
        /// Which operator is used.
        access: Access,
    },
    /// `object.@name = value`
    SetAttribute {
        /// The object.
        object: Box<Expr>,
        /// The field's name.
        name: String,
        /// The new value.
        value: Box<Expr>,
    },
    /// `new Type(args)`
    New {
        /// The class.
        class: Class,
        /// The arguments.
        args: Vec<Expr>,
        /// The object around the new one, for an inner class.
        outer: Option<Box<Expr>>,
        /// For the constant of an enum, its name and number.
        constant: Option<(String, i32)>,
    },
    /// `new Type[size]` with a list of the sizes that are given
    NewArray(Class, Box<Expr>),
    /// `this(args)` and `super(args)`, the start of every constructor.
    CallConstructor {
        /// Whether a constructor of the superclass is called.
        is_super: bool,
        /// The arguments.
        args: Vec<Expr>,
    },
    /// The closure whose code this is.
    ThisClosure,
    /// `object.&name`
    MethodPointer(Box<Expr>, String),
    /// `text =~ pattern`
    Find(Box<Expr>, Box<Expr>),
    /// `text ==~ pattern`
    Match(Box<Expr>, Box<Expr>),
    /// `object.name`
    Property {
        /// The object.
        object: Box<Expr>,
        /// The property's name.
        name: String,
        /// Which operator is used.
        access: Access,
    },
    /// `object.name = value`
    SetProperty {
        /// The object.
        object: Box<Expr>,
        /// The property's name.
        name: String,
        /// The new value.
        value: Box<Expr>,
        /// Whether a null object is left alone.
        safe: bool,
    },
    /// `object[index]`
    Index {
        /// The object.
        object: Box<Expr>,
        /// The index.
        index: Box<Expr>,
        /// Whether a null object gives null.
        safe: bool,
    },
    /// `object[index] = value`
    SetIndex {
        /// The object.
        object: Box<Expr>,
        /// The index.
        index: Box<Expr>,
        /// The new value.
        value: Box<Expr>,
        /// Whether a null object is left alone.
        safe: bool,
    },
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
        /// Which operator is used.
        access: Access,
    },
    /// `object(args)` or `object.call(args)` for an object whose type only has
    /// one abstract method, which is called.
    CallFunctional(Box<FunctionalCall>),
    /// `object."$name"` or `object."$name"(args)`
    Computed(Box<Computed>),
    /// `object."$name" = value`
    SetComputed {
        /// The object.
        object: Box<Expr>,
        /// The property's name.
        name: Box<Expr>,
        /// The new value.
        value: Box<Expr>,
        /// Whether `null` as the object is ignored.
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
        /// Where the value comes from, for the message.
        source: Option<String>,
    },
    /// `value instanceof class`
    InstanceOf(Class, Box<Expr>),
    /// A part of an assertion whose value the message shows below this column
    /// of the text.
    Record(usize, Box<Expr>),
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
