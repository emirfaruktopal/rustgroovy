# 4. Keep Java's value types

**Context.** Scripts can observe the difference between `Integer` and `Long`,
the scale of a `BigDecimal`, the iteration order of a `HashMap`, and the number
of UTF-16 units in a string.

**Decision.** Every Java number type stays distinct. `BigDecimal` is written
here on top of `num-bigint`, following Java's scale rules. Strings are stored as
Latin-1 or UTF-16.

**Consequences.** Output matches without special cases. Strings need conversion
at the edges, such as files and the terminal.
