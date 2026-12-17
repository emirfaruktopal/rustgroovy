# Architecture

## Pipeline

```text
source -> lexer -> parser -> AST -> sema -> HIR -> interpreter -> runtime + stdlib
                                             \-> (later) bytecode -> VM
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
| `sema` | Scopes, name resolution, lowering to HIR | 1 |
| `runtime` | Values, heap, metaclasses, method dispatch | 1 |
| `interp` | Executes the HIR | 1 |
| `stdlib` | GDK methods and the supported JDK classes | 1 |
| `bytecode`, `vm` | Only if measurements justify them | 6 |
| `jvm-bridge` | Optional access to Java libraries | 7 |

Dependencies point one way: `runtime` does not know about `interp`. Library
methods that call closures do so through a trait that `interp` implements, so
a VM can replace the interpreter without touching `stdlib`.

## Key choices

The reasons are in the [design decisions](adr).

- The [parser is written by hand](adr/0001-hand-written-parser.md).
- A [tree-walking interpreter over a resolved tree](adr/0002-tree-walking-interpreter.md)
  comes first.
- Objects live in a [handle-based heap with mark-sweep collection](adr/0003-handle-based-heap.md).
- Values [keep Java's types](adr/0004-java-value-model.md).
- The first versions are [single-threaded](adr/0005-single-threaded.md).

## Method dispatch

Groovy selects overloads by the runtime types of the arguments and lets
programs change classes while running. Each class has a metaclass. A call site
caches the method it found together with the receiver's class and a global
metaclass version; any metaclass change advances the version, and the next
call looks the method up again.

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
