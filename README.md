![rustgroovy: Groovy scripts without a JVM](https://raw.githubusercontent.com/emirfaruktopal/rustgroovy/main/assets/rustgroovy-banner.jpg)

# rustgroovy

A Groovy interpreter written in Rust that runs scripts without a JVM.

<a href="https://github.com/emirfaruktopal/rustgroovy/actions/workflows/ci.yml?query=branch%3Amain"><img src="https://img.shields.io/github/check-runs/emirfaruktopal/rustgroovy/main?nameFilter=test%20%28ubuntu-latest%29&amp;label=CI%20%28Linux%29&amp;logo=github" alt="CI on Linux" width="160" height="24"></a>
<a href="https://app.codecov.io/gh/emirfaruktopal/rustgroovy"><img src="https://codecov.io/gh/emirfaruktopal/rustgroovy/graph/badge.svg" alt="Coverage" width="134" height="24"></a>
<a href="https://codspeed.io/emirfaruktopal/rustgroovy"><img src="https://img.shields.io/endpoint?url=https://codspeed.io/badge.json" alt="CodSpeed" width="102" height="24"></a>
<a href="https://github.com/emirfaruktopal/rustgroovy#license"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-green" alt="License: MIT OR Apache-2.0" width="197" height="24"></a>
<a href="https://github.com/emirfaruktopal/rustgroovy/graphs/contributors"><img src="https://img.shields.io/github/contributors/emirfaruktopal/rustgroovy" alt="Contributors" width="113" height="24"></a>
<a href="https://docs.rs/rustgroovy"><img src="https://img.shields.io/docsrs/rustgroovy" alt="Documentation" width="103" height="24"></a>
<a href="https://crates.io/crates/rustgroovy"><img src="https://img.shields.io/crates/v/rustgroovy" alt="crates.io" width="132" height="24"></a>
<a href="https://deps.rs/crate/rustgroovy"><img src="https://img.shields.io/deps-rs/rustgroovy/latest" alt="Dependencies" width="182" height="24"></a>
<a href="https://codespaces.new/emirfaruktopal/rustgroovy"><img src="https://img.shields.io/badge/Open%20in-GitHub%20Codespaces-1d76db?logo=github" alt="Open in GitHub Codespaces" width="224" height="24"></a>

`rustgroovy` runs as a single binary with its own parser, bytecode interpreter, garbage collector and libraries. It covers a large subset of Groovy, is checked against [Apache Groovy](https://groovy-lang.org/) 6.0.1, starts in a few milliseconds, and can use Java libraries if Java is installed.

> This is an independent project. It is not affiliated with, sponsored by or endorsed by the Apache Software Foundation, whose trademarks include Groovy and Apache Groovy.

```groovy
import static java.lang.Math.max

record Player(String name, int points) {}

def players = [new Player('Ada', 70), new Player('Linus', 95)]
println players.findAll { it.points > 80 }*.name    // [Linus]
println max(players[0].points, players[1].points)   // 95
```

## Installation

Prebuilt binaries are published on the [Releases](https://github.com/emirfaruktopal/rustgroovy/releases) page for Linux (`x86_64`) and Windows (`x86_64`). Neither Rust nor Java is required. `SHA256SUMS` has the checksums of the archives.

### Linux

Download `rustgroovy-<version>-x86_64-linux.tar.gz`, then unpack it and copy the program to a directory on your `PATH`:

```sh
tar xzf rustgroovy-*-x86_64-linux.tar.gz
install -Dm755 rustgroovy-*-x86_64-linux/rustgroovy ~/.local/bin/rustgroovy
```

### Windows

Download `rustgroovy-<version>-x86_64-windows.zip`, unpack it and run the program in a terminal:

```powershell
.\rustgroovy.exe -e "println 6 * 7"
```

The program is not signed, so Windows may warn when it starts for the first time.

### From source

This needs a current stable Rust toolchain from [rustup](https://rustup.rs/). It is also the way for macOS, where the current version has not been tested.

```sh
cargo install --locked --config profile.release.lto=true --config profile.release.codegen-units=1 rustgroovy
```

Without the two `--config` options it builds sooner, but some scripts run up to a third slower.

## Features

- **Language:** Closures, classes, interfaces, traits, enums, records, exceptions, arrays, GStrings, ranges, regular expressions, `switch` as a value, static imports, and `assert` with the values of its condition.
- **Dynamic Groovy:** `methodMissing` and the other hooks of objects, `metaClass`, categories with `use`, `@Canonical`, `@Immutable` and their parts such as `@TupleConstructor`, enough for small DSLs.
- **Libraries:** The common methods that Groovy adds to lists, maps, strings and numbers, `File`, `groovy.json`, most of `java.time` without time zones, `printf` and `String.format`.
- **Java libraries:** With `--classpath`, scripts create Java objects, call methods, pass collections and closures, and catch exceptions. This needs Java 17 or later, from `JAVA_HOME` or the `PATH`.
- **Clear errors:** What is missing ends with "not supported yet" and the place in the script, instead of a guess. [Compatibility](https://github.com/emirfaruktopal/rustgroovy/blob/main/docs/compatibility.md) lists the known differences that remain.
- **Checked against the original:** Every conformance case has the recorded result of Apache Groovy and runs on Linux and Windows. The cases cover supported features; they do not measure how much of Groovy is supported.

### Not supported

- Gradle builds, Jenkins pipelines, Spock, Grails and `@Grab`, which need a JVM
- Threads, `Date`, and time zones other than the one of the system
- Most annotations that generate code, such as `@Builder`
- Script classes that extend Java classes, and most of the Java library without `--classpath`

## CLI Usage

```sh
rustgroovy script.groovy a b           # Run a file, with arguments in `args`
rustgroovy -e 'println 6 * 7'          # Run code from the command line
rustgroovy check script.groovy         # Check a script without running it
rustgroovy repl                        # Type code and see its value
rustgroovy --classpath a.jar x.groovy  # Use Java libraries
```

| Exit code | Meaning |
| :--- | :--- |
| `0` | The script finished |
| `1` | The script threw an exception, is not valid Groovy, or could not be read |
| `2` | Wrong command line usage |
| `3` | The script needs something that is not supported yet |

[tests/conformance/scripts](https://github.com/emirfaruktopal/rustgroovy/blob/main/tests/conformance/scripts) has longer examples: a log analysis, reports from CSV and JSON, sorting files into directories, a build DSL and more.

## Use from Rust

From version 0.1.5, the crate is also a library:

```rust
let output = rustgroovy::run("print([1, 2, 3].sum())")?;
```

Scripts are not isolated: they have the rights of your program. See the [documentation](https://docs.rs/rustgroovy).

## Performance

Seconds for the whole run, with the start of the program, on one Linux computer:

| Script | rustgroovy | Apache Groovy 6.0.1 |
| :--- | ---: | ---: |
| `println 1` | **0.001** | 0.70 |
| `fib(32)`, recursive | **0.19** | 0.73 |
| 2 million updates of a map | **0.69** | 0.95 |
| Loop with 100 million rounds | 2.51 | **0.84** |

Short scripts gain the most. In long computations the JVM compiles the code and gets ahead.

## Documentation

- [Compatibility and how it is tested](https://github.com/emirfaruktopal/rustgroovy/blob/main/docs/compatibility.md)
- [Architecture](https://github.com/emirfaruktopal/rustgroovy/blob/main/docs/architecture.md) and [design decisions](https://github.com/emirfaruktopal/rustgroovy/blob/main/docs/adr)
- [Changes in each version](https://github.com/emirfaruktopal/rustgroovy/blob/main/CHANGELOG.md)

## Contributing

Contributions are welcome. Please read [CONTRIBUTING.md](https://github.com/emirfaruktopal/rustgroovy/blob/main/CONTRIBUTING.md) for the development setup, the checks and how to add a conformance case, and follow our [Code of Conduct](https://github.com/emirfaruktopal/rustgroovy/blob/main/CODE_OF_CONDUCT.md).

## Credits

- [Apache Groovy](https://groovy-lang.org/) defines the language and the results that this project follows. Some parts are translated from its source code, see [NOTICE](https://github.com/emirfaruktopal/rustgroovy/blob/main/NOTICE).
- [groovyrs](https://github.com/MenkeTechnologies/groovyrs), which also runs Groovy without a JVM, and [Ristretto](https://github.com/theseus-rs/ristretto), a JVM written in Rust, were studied while this project was planned.

## License

* Source code: [MIT License](https://github.com/emirfaruktopal/rustgroovy/blob/main/LICENSE-MIT) or [Apache License 2.0](https://github.com/emirfaruktopal/rustgroovy/blob/main/LICENSE), at your option. The files that [NOTICE](https://github.com/emirfaruktopal/rustgroovy/blob/main/NOTICE) names are only under the Apache License 2.0, and so is the program as a whole, because it contains them.
* Documentation (`README.md`, `docs/`): [Creative Commons Attribution 4.0 International (CC-BY-4.0)](https://github.com/emirfaruktopal/rustgroovy/blob/main/LICENSE-CC-BY-4.0)
* Packages inside the program: [THIRD-PARTY-LICENSES.md](https://github.com/emirfaruktopal/rustgroovy/blob/main/THIRD-PARTY-LICENSES.md)
