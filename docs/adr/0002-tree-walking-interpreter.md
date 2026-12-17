# 2. Start with a tree-walking interpreter

**Context.** A bytecode VM is more work and harder to change while semantics
are still being discovered. In research on interpreters built with RPython and
GraalVM, AST interpreters were [roughly on par with bytecode
ones](https://stefan-marr.de/papers/oopsla-larose-et-al-ast-vs-bytecode-interpreters-in-the-age-of-meta-compilation/).
That does not settle the question for plain Rust.

**Decision.** Lower the AST to a smaller tree (HIR) in which variables are
already resolved to slots, and interpret that. Decide about bytecode in phase
6, from our own measurements.

**Consequences.** Deep recursion uses the native stack, so the interpreter
needs a depth limit that raises `StackOverflowError`. The HIR is also the
input for a later bytecode compiler.
