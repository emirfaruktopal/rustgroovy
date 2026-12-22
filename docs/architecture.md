# Architecture

## Pipeline

```text
source -> lexer -> parser -> AST -> sema -> HIR -> bytecode -> machine -> runtime + stdlib
                                             \-> tree walker (expressions without bytecode)
```

## Crates

Crates are added in the phase that first needs them, so there are no empty
placeholders.

| Crate | Purpose | Phase |
|---|---|---|
| `diagnostics` | Source locations, errors, run reports | exists |
| `cli` | The `rustgroovy` command | exists |
| `conformance` | Comparison with Apache Groovy | exists |
| `lexer`, `ast`, `parser` | Source text to syntax tree | exists |
| `regex` | Regular expressions with the rules of `java.util.regex` | exists |
| `sema` | Scopes, name resolution, lowering to HIR | exists |
| `runtime` | Values, heap, operators, conversions, overload selection | exists |
| `interp` | Compiles the HIR to bytecode and runs it; walks the tree of some expressions | exists |
| `stdlib` | GDK methods and the supported JDK classes | exists |
| `jvm-bridge` | Optional access to Java libraries | 7 |

Dependencies point one way: `runtime` does not know about `interp`. Library
methods that call closures do so through a trait that `interp` implements, so
bytecode can replace the tree walker without touching `stdlib`.

## Key choices

The reasons are in the [design decisions](adr).

- The [parser is written by hand](adr/0001-hand-written-parser.md).
- A [tree-walking interpreter over a resolved tree](adr/0002-tree-walking-interpreter.md)
  comes first, and [register bytecode](adr/0007-register-bytecode.md) replaces it
  in parts.
- Objects live in a [handle-based heap with mark-sweep collection](adr/0003-handle-based-heap.md).
- Values [keep Java's types](adr/0004-java-value-model.md).
- The first versions are [single-threaded](adr/0005-single-threaded.md).

## Bytecode

`interp` compiles a body the first time that it runs (`bytecode.rs`) and runs it
on a register machine (`machine.rs`). The registers are the local variables and
the temporary values, and lie on the interpreter's stack. All statements have
instructions, and of the expressions numbers, all variables, comparisons,
conditions, properties, `x[i]` and calls. Other expressions, calls with `*list`
arguments or computed names, and the condition of an `assert` are handed to the
tree walker, one at a time.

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

The runtime reserves one value kind for foreign objects. A later, optional
crate can use it to load a JVM through JNI. The hard parts are cycles that
span two garbage collectors, and Java code calling back into closures.
