# Architecture

## Pipeline

```text
source -> lexer -> parser -> AST -> sema -> HIR -> bytecode -> machine -> runtime + stdlib
```

## Crates

Crates are added in the phase that first needs them, so there are no empty
placeholders.

| Crate | Purpose | Phase |
|---|---|---|
| `diagnostics` | Source locations, errors, run reports | exists |
| `cli` | The crate `rustgroovy`: the command and the library | exists |
| `conformance` | Comparison with Apache Groovy | exists |
| `lexer`, `ast`, `parser` | Source text to syntax tree | exists |
| `regex` | Regular expressions with the rules of `java.util.regex` | exists |
| `sema` | Scopes, name resolution, lowering to HIR | exists |
| `runtime` | Values, heap, operators, conversions, overload selection | exists |
| `interp` | Compiles the HIR to bytecode and runs it | exists |
| `stdlib` | GDK methods and the supported JDK classes | exists |
| `jvm` | Optional access to Java classes | exists |

Dependencies point one way: `runtime` does not know about `interp`. Library
methods that call closures do so through a trait that `interp` implements.

## Key choices

The reasons are in the [design decisions](adr).

- The [parser is written by hand](adr/0001-hand-written-parser.md).
- [Register bytecode](adr/0007-register-bytecode.md) replaced the [tree-walking
  interpreter](adr/0002-tree-walking-interpreter.md) that came first.
- Objects live in a [handle-based heap with mark-sweep collection](adr/0003-handle-based-heap.md).
- Values [keep Java's types](adr/0004-java-value-model.md).
- Java libraries run in [a JVM in its own process](adr/0008-jvm-in-its-own-process.md).
- The first versions are [single-threaded](adr/0005-single-threaded.md).

## Bytecode

`interp` compiles a body the first time that it runs (`bytecode.rs`) and runs it
on a register machine (`machine.rs`). The registers are the local variables and
the temporary values, and lie on the interpreter's stack, where the garbage
collector finds them. Common expressions have instructions of their own. The
others share `Apply`, which gets the values of their parts, and `CallSpecial`,
for example for calls with `*list` arguments or computed names (`eval.rs`).

`Try` registers where a fault goes on, and `EndTry` ends that; code without a
fault pays for nothing else. Each `finally` block is compiled once. A register
tells it where to go on afterwards, for example with a `return`, and the fault
that it interrupts waits in `Interpreter::faults`.

Most calls of methods and closures of the script do not use the stack of the
thread. They count as `FRAME` bytes of it, so that `StackOverflowError` comes at
a similar depth for all kinds of calls.

## Method dispatch

`sema` finds the methods of the script by name, and `runtime` chooses
between overloads with the same distances as Apache Groovy. Library methods are
found by class and name in `stdlib`. `crates/runtime/data/methods.txt` lists all
methods that the classes have in Apache Groovy, so that a method that is missing
there throws `MissingMethodException`, and one that is only missing here is
reported as unsupported.

Overloads are selected by the runtime types of the arguments. What a script adds
through `metaClass` or a category is kept next to the classes, in `interp`, and
looked up at each call. The methods of the script's classes are looked up once
per class, name and calling class, and the place of a call or property remembers
the last one as long as there are no additions.

## Closures

`sema` decides which variables a closure captures; those live in shared cells,
all others on the stack. Names that are not variables are looked up while
running, in the owner and the delegate as `resolveStrategy` says. Library
methods call closures through the `Host` trait of `runtime`.

## Regular expressions

The crates for Rust do not support lookaround and backreferences, or differ from
Java in what they match. `regex` is a backtracking matcher that copies Java,
including some surprising details. It refuses the few patterns where copying
Java would need its internal state, such as a repeated group that can be empty.

## REPL

A session is one script that grows: `sema` resolves each new piece of code
together with the names from before, and `interp` keeps the heap and the
variables between runs.

## Garbage collection

The heap only collects at safepoints: when a method is called and after each
round of a loop. Until then every value stays valid. A value that is needed
after a safepoint must be on the interpreter's stack, where the collector
finds it. The hidden option `--always-collect` collects at every safepoint, so
that a forgotten value shows up in tests.

## Errors

There are two kinds, and they never mix:

- **Invalid**: Apache Groovy would reject the program too.
- **Unsupported**: the program may be fine, but something is missing here. It
  has its own exit code, 3.

Groovy exceptions are values of the running program, not diagnostics.

## JVM bridge

With `--classpath`, scripts can use Java classes, which run in a JVM [in a process
of its own](adr/0008-jvm-in-its-own-process.md). `sema` asks the crate `jvm` for
names that no other class has, and the first question starts the JVM. The class
gets a `Definition` like any other, marked with `is_java`, with its superclass and
interfaces; a class that also exists here is that one.

`interp/src/java.rs` calls methods. The JVM lists the signatures for a name once,
`runtime` chooses one, and the arguments are copied. An object that stays in the
JVM is an `Instance` whose only field is its number there, so equality, order,
text and operators reach its methods like those of a script class.
`jvm/java/Bridge.java` is the other half; its compiled class is embedded in the
program.

Collections and arrays exist on both sides, so that the library methods here work on
them (`jvm/src/shared.rs`). Only one side runs at a time, and it hands over its
changes with each call and each answer. Here, `Heap::object_mut` marks what may have
changed. The JVM compares with a copy instead, because Java code changes collections
directly. For `HashMap` it also reads the size of the table, which decides about the
order. After a garbage collection, the JVM is told which objects it can forget. A
collection with changes that the JVM does not know yet is kept until it does.

Collections of all other classes stay in the JVM as well. Their own methods run
there, and a loop uses their iterator. For the methods that Groovy adds,
`interp/src/java_collections.rs` copies the collection into an `ArrayList`,
`LinkedHashSet` or `LinkedHashMap` and calls the library with that. It only does so
for methods that read, and refuses the result if a closure changed the collection
meanwhile, because the copy did not see it.

Exceptions of library classes that exist here, such as `IllegalStateException`,
are shared in the same way: their class, message and cause. Those of other classes
stay in the JVM like any object. What Java code throws becomes a `Fault::Thrown`,
which `try` handles like a `throw` in the script. An error in the bridge itself is
never one, so a script cannot catch it.

A closure is a `java.lang.reflect.Proxy` in the JVM. When Java code calls it, the
answer to the request is a callback (`jvm/src/closures.rs`). Then the two sides
change roles: the interpreter runs the closure and can send requests as usual,
until it answers the callback. The closure stays alive until the JVM reports that
its proxy was collected. An exception that Java does not have, such as one of a
script class, is replaced by one of the closest class above it that Java has. It
must come back as it is; otherwise the call is refused, because Java code would
have seen the wrong exception.
