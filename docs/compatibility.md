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
| unsupported | Refused with a clear message; output so far was right | yes |
| MISMATCH | Anything else, including crashes and hangs | no |

| Command | What it does | Needs Groovy |
|---|---|---|
| `cargo conformance check [FILTER]` | Compares this implementation with the records | no |
| `cargo conformance record` | Records results again | yes |
| `cargo conformance verify` | Checks the records against Apache Groovy | yes |

`tests/conformance/origin.json` names the versions used for recording. Locale
and time zone are fixed to `en_US` and UTC, because even `toUpperCase()`
depends on them.

### Known limits

- Recording runs all scripts in one JVM to save about a second per script.
  Metaclasses, locale and time zone are reset between scripts; system
  properties are not.
- Scripts cannot call `System.exit` or read standard input.
- Standard error is not compared.
