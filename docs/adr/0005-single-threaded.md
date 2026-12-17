# 5. Single-threaded at first

**Context.** Sharing the heap between threads would affect every object access
and the collector.

**Decision.** One thread per interpreter. `Thread` and `async` are reported as
unsupported.

**Consequences.** Simpler and faster object access. Adding threads later means
redesigning the heap; we accept that.
