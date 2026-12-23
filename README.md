# rustgroovy

An independent implementation of the Groovy language in Rust. The goal is to
run a well-defined subset of Groovy scripts without a JVM, with the same
results as [Apache Groovy](https://groovy-lang.org/) 6.0.1.

This is an independent project. It is not affiliated with, sponsored by or
endorsed by the Apache Software Foundation, whose trademarks include Groovy and
Apache Groovy.

> **Status: early.** It runs scripts that use numbers, strings, lists, maps,
> ranges, closures, regular expressions, functions, and their own classes,
> interfaces, traits, enums and exceptions with `try`, `catch` and `finally`. A
> failed `assert` shows the values of its condition like Groovy's power
> assertions. Small DSLs work with `methodMissing` and the other hooks of
> objects, `metaClass`, categories with `use`, `@Canonical` and `@Immutable`.
> Records, `switch` as a value and static imports work as well.
> Of the libraries, `File`, `groovy.json`, most of `java.time` without time
> zones, `printf` and `String.format`, and `RoundingMode` are there, with
> `import` where Groovy needs it. Most annotations that generate code, threads and
> most of the Java library do not work yet and are refused with a "not
> supported yet" message. The [roadmap](docs/roadmap.md) shows what was built so
> far.

## What to expect

- Fast startup. Java classes and libraries work with `--classpath`, see below, if
  a JVM is installed.
- A clear error for anything unsupported, never a silently wrong result.
- Behavior checked against the real Apache Groovy.

It will not run Gradle builds, Jenkins pipelines, Spock, Grails or `@Grab`:
those need a JVM. It also does not aim to beat a warmed-up JVM in long
computations. [Compatibility](docs/compatibility.md) has the details.

## Download

The [releases](https://github.com/emirfaruktopal/rustgroovy/releases) have the
program for 64-bit Linux (`.tar.gz`) and Windows (`.zip`). Unpack the archive and
run the program in a terminal:

```sh
./rustgroovy script.groovy    # on Windows: .\rustgroovy.exe script.groovy
```

The Windows program is not signed, so Windows may warn when it starts for the
first time. `SHA256SUMS` has the checksums of the archives. On other systems,
build it yourself.

## Building

You need a current stable Rust toolchain from [rustup](https://rustup.rs/).

```sh
cargo build --release
./target/release/rustgroovy --version
```

## Usage

```sh
rustgroovy script.groovy a b         # run a file, with arguments in `args`
rustgroovy -e 'println 6 * 7'        # run code from the command line
rustgroovy check script.groovy       # check without running
rustgroovy repl                      # type code and see its value
rustgroovy --classpath a.jar x.groovy # use Java classes
```

With `--classpath`, a script can use Java classes: create objects, call methods,
read and set properties, pass lists, maps, arrays and closures, and catch
exceptions. This needs Java 17 or later, from `JAVA_HOME` or the `PATH`; see
[Compatibility](docs/compatibility.md#java-classes-with---classpath).

| Exit code | Meaning |
|---|---|
| 0 | The script finished |
| 1 | The script threw an exception, is not valid Groovy, or could not be read |
| 2 | Wrong command line usage |
| 3 | The script needs something not supported yet |

[tests/conformance/scripts](tests/conformance/scripts) has longer examples: a
log analysis, reports from CSV and JSON, sorting files into directories, a
build DSL and more.

## Testing

```sh
cargo test
cargo conformance check    # compare with the recorded Apache Groovy results
```

Neither needs Groovy, but the tests of `--classpath` need Java 17 or later.
[CONTRIBUTING.md](CONTRIBUTING.md) explains how to add
cases.

## Documentation

- [Architecture](docs/architecture.md)
- [Compatibility and how it is tested](docs/compatibility.md)
- [Changes in each version](CHANGELOG.md)
- [Roadmap](docs/roadmap.md)
- [Design decisions](docs/adr)
- [Türkçe: onaylanan ilk plan](docs/tr/plan.md)

## Related projects

- [groovyrs](https://github.com/MenkeTechnologies/groovyrs) also runs Groovy
  without a JVM, as a frontend for the fusevm virtual machine. It is further
  along today.
- [Ristretto](https://github.com/theseus-rs/ristretto) is a JVM written in Rust
  that states it can run Groovy.

## License

[Apache License 2.0](LICENSE), see also [NOTICE](NOTICE). The program contains
other packages, whose licenses are in
[THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md).
