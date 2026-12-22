# 7. Move to register bytecode in parts

**Context.** [Decision 2](0002-tree-walking-interpreter.md) left bytecode to
our own measurements, and the roadmap asks for a prototype that is at least 1.5
times faster. The prototype was measured on 2026-12-22 against the interpreter
of `38d3e53`, after its repeated work had been removed:

| Benchmark | Tree | Bytecode | Speed |
|---|---|---|---|
| `calls` | 112.8 ms | 18.3 ms | 6.2× |
| `loop` | 322.9 ms | 89.9 ms | 3.6× |

It covered numbers, local variables, loops and calls of script methods. All
other code still went through the tree and ran at 0.92 to 1.23 times the speed.
The 154 conformance cases passed, and random programs gave the same results.

**Decision.** Compile the HIR to code for a register machine whose registers are
the slots of the existing stack. Do it in parts: whatever the compiler does not
know yet still runs through the tree. The code lives in `interp`, not in crates
of its own, because both ways share the stack, the heap and the calls. The tree
walker is removed once nothing needs it. The prototype itself is not used.

**Consequences.** Until the move is complete, some rules exist twice, so every
part has to pass all cases, also with `--always-collect`, and random programs
must give the same results before and after it. Code that mixes both ways gains
little: closures and class methods only get faster once they are compiled too.
Calls between compiled methods no longer use the native stack, so
`StackOverflowError` needs a limit of its own.
