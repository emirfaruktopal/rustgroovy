# Changes

## 0.1.1 (2026-12-23)

More of the syntax of Groovy:

- Static imports: `import static java.lang.Math.max`, also with `*` and `as`.
- `switch` as a value, with `->` or `yield`, and arrows and lists of values in
  `switch` statements.
- Records.
- `@CompileStatic`, `@TypeChecked`, `@CompileDynamic`, `@Deprecated`,
  `@SuppressWarnings`, `@FunctionalInterface` and `@SafeVarargs`.
  [docs/compatibility.md](https://github.com/emirfaruktopal/rustgroovy/blob/main/docs/compatibility.md)
  says where static code can still behave differently.
- `new AssertionError('text')`.

## 0.1.0 (2026-12-23)

The first version. It runs a subset of Groovy without a JVM and is checked
against Apache Groovy 6.0.1. What it does not support ends with a "not supported
yet" message and exit code 3.

- **Language:** numbers, strings, lists, maps, ranges, arrays, closures, regular
  expressions, functions, classes, interfaces, traits, enums, exceptions and power
  assertions.
- **Dynamic features:** `methodMissing` and the other hooks of objects,
  `metaClass`, categories, `@Canonical` and `@Immutable`.
- **Libraries:** the common methods that Groovy adds to Java classes, `File`,
  `groovy.json`, most of `java.time` without time zones, `printf` and
  `String.format`.
- **Java:** classes and libraries with `--classpath`, if Java 17 or later is
  installed.
- **Command line:** scripts, `-e`, `check` and `repl`.

Not supported are, among others, static imports, `@Grab`, threads, script classes
that extend Java classes, and most of the Java library without `--classpath`.
[docs/compatibility.md](https://github.com/emirfaruktopal/rustgroovy/blob/main/docs/compatibility.md)
lists the known differences.

It is developed and tested on Linux and Windows. It has not been tested on macOS
lately.
