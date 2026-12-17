# 3. A handle-based heap with mark-sweep collection

**Context.** Closures and objects easily form cycles, which reference counting
leaks. `gc-arena` can only collect while no code that uses its objects is
running, which does not fit a recursive interpreter.

**Decision.** The runtime owns all objects. Code refers to them by a handle: an
index plus a generation number. Live values sit on a stack the runtime can
scan, and collection happens only at safepoints, meaning calls and loop
back-edges.

**Consequences.** No unsafe code. A forgotten root leads to a stale handle,
which is detected, instead of memory corruption. Each access costs an
indirection and a check. Library methods that call closures must register the
objects they hold. A stress mode that collects at every safepoint runs in the
tests.
