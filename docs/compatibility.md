# Compatibility

The target is Apache Groovy **6.0.1**. Moving to another release is a separate
change, because even patch releases change behavior.

## Not possible without a JVM

- Java libraries, `@Grab`, JDBC, Swing
- Gradle, Jenkins, Spock, Grails
- AST transformations written by users
- Java reflection beyond the classes implemented here

Rejected with an error until implemented: threads, `async`/`await`, and
`@CompileStatic`, which cannot simply be ignored because it can change which
method is called.

## How it is tested

Each case in `tests/conformance` is a script with the recorded behavior of
Apache Groovy next to it. Compared are:

- standard output, byte for byte
- the exit code
- class and message of an exception that ends the script
- for compile errors, the line but not the wording

| Result | Meaning | Allowed |
|---|---|---|
| pass | Same behavior | yes |
| unsupported | Refused with a clear message; output so far was right | if listed in `tests/conformance/pending.txt` |
| MISMATCH | Anything else, including crashes and hangs | no |

| Command | What it does | Needs Groovy |
|---|---|---|
| `cargo conformance check [FILTER]` | Compares this implementation with the records | no |
| `cargo conformance check --always-collect` | The same, collecting garbage as often as possible | no |
| `cargo conformance record` | Records results again | yes |
| `cargo conformance verify` | Checks the records against Apache Groovy | yes |

`tests/conformance/origin.json` names the versions used for recording. Locale
and time zone are fixed to `en_US` and UTC, because even `toUpperCase()`
depends on them.

Besides these cases, `crates/sema/tests/fuzz.rs` feeds damaged scripts to the
parser, which must never panic. `RUSTGROOVY_FUZZ_ROUNDS` and
`RUSTGROOVY_FUZZ_SEED` start a longer or different run.

## Known differences

- `**` and `Math.pow` with fractions can differ in the last digit, because Java
  and Rust use different approximations.
- "Possible solutions" in error messages can come in another order if several
  fit equally well. In Apache Groovy that order can also change between JVMs.
- Some programs run here although the compiler of Apache Groovy 6.0.1 fails on
  them with an internal error or writes invalid bytecode, for example
  `(Number) (a ? b : b)` with an `int b`.
- `$/` strings accept a few odd combinations of `$` and `/` that Apache Groovy
  refuses.

### Refused on purpose

Some expressions mean something surprising in Apache Groovy. They are refused
until they behave the same:

- `(x) in (y)`, and `(x & y)` before another value, which Groovy takes for casts
- a cast to `Object`, `Number` or an interface where it decides which method is
  called, as in `1 + (Object) 2`

### Limits of the tests

- Recording runs all scripts in one JVM to save about a second per script.
  Metaclasses, locale and time zone are reset between scripts; system
  properties are not.
- Scripts cannot call `System.exit` or read standard input.
- Standard error is not compared.
