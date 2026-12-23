![rustgroovy: Groovy scripts without a JVM](assets/rustgroovy-banner.jpg)

# rustgroovy

A Groovy interpreter written in Rust that runs scripts without a JVM.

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
cargo install --git https://github.com/emirfaruktopal/rustgroovy rustgroovy-cli
```

### Uninstalling

Delete the program. It keeps no settings or other files.

## Features

- **Language:** Closures, classes, interfaces, traits, enums, records, exceptions, arrays, GStrings, ranges, regular expressions, `switch` as a value, static imports, and `assert` with the values of its condition.
- **Dynamic Groovy:** `methodMissing` and the other hooks of objects, `metaClass`, categories with `use`, `@Canonical` and `@Immutable`, enough for small DSLs.
- **Libraries:** The common methods that Groovy adds to lists, maps, strings and numbers, `File`, `groovy.json`, most of `java.time` without time zones, `printf` and `String.format`.
- **Java libraries:** With `--classpath`, scripts create Java objects, call methods, pass collections and closures, and catch exceptions. This needs Java 17 or later, from `JAVA_HOME` or the `PATH`.
- **Clear errors:** What is missing ends with "not supported yet" and the place in the script, instead of a guess. [Compatibility](docs/compatibility.md) lists the known differences that remain.
- **Checked against the original:** Every conformance case has the recorded result of Apache Groovy and runs on Linux and Windows. The cases cover supported features; they do not measure how much of Groovy is supported.

### Not supported

- Gradle builds, Jenkins pipelines, Spock, Grails and `@Grab`, which need a JVM
- Threads, time zones and the current time, such as `new Date()`
- Most annotations that generate code, such as `@ToString`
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

[tests/conformance/scripts](tests/conformance/scripts) has longer examples: a log analysis, reports from CSV and JSON, sorting files into directories, a build DSL and more.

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

- [Compatibility and how it is tested](docs/compatibility.md)
- [Architecture](docs/architecture.md) and [design decisions](docs/adr)
- [Changes in each version](CHANGELOG.md)
- [Roadmap](docs/roadmap.md)
- [Türkçe: onaylanan ilk plan](docs/tr/plan.md)

## Related Projects

- [groovyrs](https://github.com/MenkeTechnologies/groovyrs) also runs Groovy without a JVM, as a frontend for the fusevm virtual machine.
- [Ristretto](https://github.com/theseus-rs/ristretto) is a JVM written in Rust that states it can run Groovy.

## Contributing

Contributions are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) for the development setup, the checks and how to add a conformance case, and follow our [Code of Conduct](CODE_OF_CONDUCT.md).

```sh
cargo test
cargo conformance check    # Compare with the recorded results of Apache Groovy
```

Neither needs Groovy, but the tests of `--classpath` need Java 17 or later.

## License

* Source code: [MIT License](LICENSE-MIT) or [Apache License 2.0](LICENSE), at your option. The files that [NOTICE](NOTICE) names are only under the Apache License 2.0, and so is the program as a whole, because it contains them.
* Documentation (`README.md`, `docs/`): [Creative Commons Attribution 4.0 International (CC-BY-4.0)](LICENSE-CC-BY-4.0)
* Packages inside the program: [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md)
