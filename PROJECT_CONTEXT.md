# Project Context

The persistent technical context of this repository, kept as `CLAUDE.md`
section 15 requires. Read it together with `CLAUDE.md` before changing
anything, and verify it against the code. User-facing documentation lives in
`README.md` and `docs/`; this file does not repeat it.

## Purpose

`rustgroovy` (about the name see `docs/adr/0006-license-and-name.md`) is an
independent implementation of the Groovy language in Rust. It runs a defined
subset of Groovy scripts without a JVM and must give the same results as
Apache Groovy 6.0.1. Anything it cannot do yet is refused with a
"not supported yet" error (exit code 3), never a silently wrong result.

It is meant for scripts that need no Java libraries. Gradle, Jenkins, Spock,
Grails and `@Grab` are out of scope because they need a JVM (`README.md`,
`docs/roadmap.md`).

## Technology

- Rust, edition 2024, `rust-version = "1.100"`, stable toolchain with clippy
  and rustfmt (`Cargo.toml`, `rust-toolchain.toml`).
- Workspace lints: `unsafe_code = "forbid"`, clippy `all`, `unwrap_used`, `todo` and
  `dbg_macro` warn; CI denies warnings. Only `crates/cli`, whose library is the public API,
  sets `missing_docs`: in the internal crates it led to comments that repeat a name.
  `clippy.toml` allows `unwrap` in tests.
- Dependencies: `num-bigint`, `iana-time-zone` (only for the name of the system's time zone), `clap`, `annotate-snippets`, `serde`,
  `serde_json`, `tempfile`. Nothing else.
- Apache Groovy 6.0.1 on a JDK is needed only to record expected results
  (`tests/conformance/origin.json` names Java 27.0.1.1).
- Java 17 or later is needed to run scripts with `--classpath`, and for their tests.
- The code is under MIT or Apache-2.0, except for the files in `NOTICE`, which are
  under Apache-2.0 only, and so is the program as a whole. The documentation is under
  CC-BY-4.0 (0006). Only `conformance` has `publish = false`. `THIRD-PARTY-LICENSES.md`
  lists the packages inside the program.

## Architecture

```text
source -> lexer -> parser -> AST -> sema -> HIR -> interp (bytecode) -> runtime + stdlib
```

| Crate | Role |
|---|---|
| `diagnostics` | Source locations, errors (invalid vs. unsupported), run reports |
| `lexer`, `ast`, `parser` | Hand-written lexer and recursive descent parser |
| `sema` | Scopes, name and import resolution, traits, `@Canonical`/`@Immutable` and their parts (`transform/`), lowering to HIR |
| `runtime` | Values, handle-based heap with mark-sweep GC, operators, conversions, overload choice, method tables |
| `interp` | Register bytecode and the machine that runs it; hooks, metaclass additions, categories, power assertions |
| `stdlib` | GDK methods and the supported JDK classes (`File`, `printf`, JSON, `java.time`, regex, collections, ...) |
| `jvm` | Finds and calls Java classes through a JVM in its own process (`--classpath`) |
| `regex` | Backtracking matcher with the rules of `java.util.regex` |
| `cli` | The crate `rustgroovy`: the binary (run a file, `-e`, `check`, `repl`; `command.rs`) and a small public library (`lib.rs`) |
| `conformance` | Runs cases on rustgroovy and compares them with recorded Apache Groovy results |

`runtime` does not depend on `interp`; library code calls closures through
the `Host` trait (`docs/architecture.md`).

## Repository layout

- `crates/` — the crates above; integration tests in `crates/*/tests`.
- `crates/runtime/data/` — `classes.txt` and `methods.txt`, generated from
  Apache Groovy by `classes.groovy` and `methods.groovy`, and `statics.txt`, the
  static members for static imports, by `statics.groovy`. `shared.txt`, by `shared.groovy`, has the
  library methods that `Class.&name` can call for objects of subclasses. `zones.txt` has the time
  zones, written by `zones.groovy`.
- `tests/conformance/<area>/<name>.groovy` with `.expected.json` — 253 cases
  in `closures`, `collections`, `core`, `dsl`, `errors`, `exceptions`,
  `isolation`, `jvm`, `objects`, `regex` and `scripts` (ten longer, realistic scripts
  written for this project). `pending.txt` lists cases allowed to be unsupported
  (currently none).
- `docs/` — architecture, compatibility, roadmap, design decisions
  (`docs/adr/0001`–`0008`), and the first approved plan in Turkish
  (`docs/tr/plan.md`, not updated).
- `.github/workflows/ci.yml` (fmt, clippy, tests and conformance on Linux
  and Windows, line coverage for Codecov), `macos.yml` (the same tests on macOS), `codspeed.yml` (speed of the scripts
  that `codspeed.yml` in the root lists), `oracle.yml` (checks records against a real Groovy) and
  `release.yml` (programs for Linux and Windows, draft releases). `.github/dependabot.yml`
  asks for updates of crates and actions once a week.
- `CLAUDE.md` — working rules for agents. It is the maintainer's untracked
  file and must not be committed or edited.

## Development workflow

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo conformance check
cargo conformance check --always-collect   # collects garbage at every safepoint
cargo conformance record                   # needs groovy 6.0.1; re-records all cases
```

Every behavior change comes with a conformance case whose expected output is
recorded from Apache Groovy (`CONTRIBUTING.md`). In practice, differences
were also found by running the same snippet on `groovy` and on
`target/release/rustgroovy`; random programs and `--always-collect` found
bugs that hand-written cases missed. When probing by hand, set
`JAVA_OPTS="-Duser.language=en -Duser.country=US -Duser.timezone=UTC"`
(and `LC_ALL=C.UTF-8` for operating system messages), as the recorder does.

The maintainer approves each phase and each step separately; commits and
pushes happen only on their explicit request, and commits carry no
`Co-Authored-By: Claude` lines.

## Status

Current stage: **all planned phases are done**. Phase 7, the bridge to Java, met
its criterion on 2026-12-23: three scripts with real libraries give the results of
Groovy. Everything up to `188de25` is pushed. The first
release, `v0.1.0` (`f7f79cb`), was published on GitHub on 2026-12-23 for Linux and
Windows. All code runs as bytecode, and the tree walker is gone. Static imports, `switch`
as a value, records and annotations such as `@CompileStatic` came after it; they are
pushed (`a9257f9`). Version `v0.1.1` (`ebf445c`) with them was
published on 2026-12-23. Version `v0.1.2` (`e8a8f69`), with rewritten code for
dates and `BitSet`, was published on 2026-12-24. Version `v0.1.3` (`a5d69fa`), with
`@ToString`, `@Field`, `?=`, `now()` and corrections, was published on 2026-12-24. Version
`v0.1.4` (`8200625`), with `@EqualsAndHashCode`, `@TupleConstructor`, objects in `toJson` and
`JsonGenerator`, was published on 2026-12-24, also on crates.io. Version
`v0.1.5` (`b0716a5`), with the library, was published on GitHub on 2026-12-24 and on
crates.io on 2026-12-25. Version `v0.1.6` (`38a7c37`), with corrected `boolean`
properties, was published on GitHub and on crates.io on 2026-12-25. Version `v0.1.7`
(`51cd32f`), with corrected getters of `metaClass`, was published on both on the same day.
So were versions `v0.1.8` (`265b2c3`), with static getters of `metaClass`, `v0.1.9`
(`a898c68`), with static setters, `v0.1.10` (`dbd1874`), with static methods that hide
inherited ones, `v0.1.11` (`d873016`), with corrected iterators and parts of maps, and
`v0.1.12` (`f3379f7`), with `GroovyObject` and type checks against classes of Java. Versions
`v0.1.13` (`25b2f9a`), with corrected properties of `metaClass`, and `v0.1.14` (`6a85ebe`),
with constants of enums that see what `metaClass` adds, followed on 2026-12-26. So did
`v0.1.15` (`1a4abc3`), with static initializers that run when they do in Groovy. So did
`v0.1.16` (`108c043`), with the properties of classes such as `canonicalName`. So did
`v0.1.17` (`a013a05`), with objects that find what `metaClass.static` adds. So did
`v0.1.18` (`137a5da`), which is as fast as `0.1.16` again after a script changed a `metaClass`.
So did `v0.1.19` (`b519497`), with a `GString` that finds what is added to `String`.
So did `v0.1.20` (`1091a84`), with corrected properties of categories.
So did `v0.1.21` (`baf5842`), in which objects with a metaclass of their own keep what was added
to their class.
So did `v0.1.22` (`ae38a34`), with simpler code and the same behavior.
So did `v0.1.23` (`dacaa02`), in which methods that `metaClass` added compete with all others and
also take the items of a list.
So did `v0.1.24` (`0eab669`), in which the same is true for methods of categories.
So did `v0.1.25` (`b93271f`), in which the methods that categories have for closures are found.
So did `v0.1.26` (`bc8e577`), in which methods of the script compete with those of categories.
So did `v0.1.27` (`8e5dcba`), in which classes use their own private methods first, and private
methods and closures in maps give way to categories.
So did `v0.1.28` (`a38e93a`), in which methods that `metaClass` adds no longer replace private
ones.
So did `v0.1.29` (`739dabc`), in which the code of a class uses declared methods before those that
`metaClass` added to a subclass.
So did `v0.1.30` (`1a0f9f7`), in which the closures that `withDefault` makes can be called as
methods.
So did `v0.1.31` (`b31dca5`), in which the fields of traits get their values when they do in
Groovy.
So did `v0.1.32` (`4d9c92e`), in which method closures know how many parameters their methods
have.
So did `v0.1.33` (`60f392d`), with time zones, `Date`, `Calendar` and dates in JSON.
So did `v0.1.34` (`8bdd1df`), on 2027-01-02, which refuses huge lists and strings.
So did `v0.1.35` (`7645755`), on 2027-01-02, in which `Class.&name` calls methods of objects.
So did `v0.1.36` (`188de25`), on 2027-01-02, in which these calls are fast.

| Phase | Scope | State |
|---|---|---|
| 0 | Workspace, CI, diagnostics, conformance runner | Done |
| 1 | Types, operators, control flow, functions, strings, GC, `-e`, `check` | Done |
| 2 | Lists, maps, ranges, closures, lazy GStrings, regex, GDK methods, REPL | Done |
| 3 | Classes, inheritance, dispatch, properties, enums, exceptions, power assertions | Done |
| 4 | Object hooks, `metaClass`, categories, traits, `@Canonical`, `@Immutable`, sample DSLs | Done |
| 5 | JSON, files, dates, formatting | Done |
| 6 | Profiling; move to bytecode, as the prototype was 1.5× faster or more | Done |
| 7 | Optional JVM bridge | Done |

Phase 5 steps, as approved by the maintainer on 2026-12-19:

1. `printf`, `sprintf`, `String.format` — done (`a766329`)
2. Imports: single, aliased and package imports — done (`b9268f5`)
3. `java.io.File` and `withWriter` — done (`b15fef1`)
4. JSON: `JsonSlurper`, `JsonOutput`, `JsonBuilder`, with a hand-written
   parser — done (`240d923`)
5. `java.time` without time-zone-dependent APIs — done (`4875d2d`); those with time zones came
   on 2026-12-31
6. Real scripts as conformance cases; README and roadmap update — done
   (`d0b1434`); all ten scripts pass

Phase 6 steps, as approved by the maintainer on 2026-12-22. The maintainer
approves each step before it starts:

1. Remove the copying in `list.get(i)` and `StringBuilder` appends — done
   (`b0673f6`)
2. Benchmarks in the repository, and a check for operations whose time grows
   faster than their data, and fixes for what it finds — done (`439b187`)
3. Link-time optimization, and the lookup of methods by name that it needed —
   done (`9b114c8`)
4. Faster interpreter: remember which function a call chooses and the results of
   class checks, and allocate less per call — done (`38d3e53`)
5. Bytecode prototype for numbers, variables, loops and calls; dropped unless it
   is 1.5× faster than the interpreter after step 4 — done: 6.2× on `calls`, 3.6×
   on `loop`, no gain where the code still ran through the tree
6. Decision in `docs/adr`, roadmap and this file — done: move to bytecode in
   parts (`docs/adr/0007`)

Steps for the move, planned on 2026-12-22. The maintainer approved steps 7 to
11 and decides about each further one before it starts. Each is a commit of its own;
results must not change, and no benchmark may get more than 5% slower:

7. Compiler and register machine for what the prototype covered, for all
   bodies: main statements, methods, closures, class methods and initializers.
   Limit for deep recursion. Everything else falls back to the tree. — done
   (`2193d56`); also reads and writes of shared variables, fields and globals
8. All other statements: `for (x in y)`, `switch`, `try`, `throw`, `assert`,
   multiple assignment. The tree walker for statements is removed. — done
   (`9e55cd7`); the REPL moved with it, as its statements needed the walker
9. Method calls on objects, calls of closures, `super` and constructors, with the
   found method kept at the place of the call. — done (`1276dde`)
10. Properties and `x[i]` — done (`aaf656b`). Afterwards
    `objects` and `closures` should be at least 1.3× faster than `38d3e53`;
    if not, the rest of the move is reconsidered. They are 2.7× and 1.4× faster.
11. The remaining expressions. The tree walker is removed. — done (`6d57e98`)
12. Final comparison — done (`dc87206`). It found wrong results in the parser and
    with null in captured variables and in `?:` (all fixed).

Phase 7 steps, as approved by the maintainer on 2026-12-23. The maintainer
approves each step before it starts:

1. Prototype outside the repository, and a decision — done. Limits:
   100 ms to the first Java result, 20 µs per call; both were met
2. `--classpath`, imports of Java classes, new objects, method calls — done
   (`7e836e7`)
3. Fields, properties, conversion of lists, maps, arrays and strings — done
   (`d8a6be9`)
4. Java exceptions in `try`/`catch` — done (`af08569`). The
   release of unused Java objects came with step 3
5. Closures as Java interfaces, called back by Java — done (`dfa41ac`)
6. Three scripts with real libraries compared with Groovy, CI, documents — done
   (`669e1ed`)

Out of scope: `@Grab`, extending Java classes, closures called from other
threads, Gradle and Jenkins.

Last verified on 2027-01-02 on Linux: fmt and clippy clean; `cargo test
--workspace` 132 passed, 0 failed; `cargo conformance check` (also with
`--always-collect`, and with the release build) 253 passed, 0 unsupported, 0 mismatched;
`cargo conformance verify` 253 verified, 0 stale. Everything up to `60f392d` also
passed on Windows in CI, except `ba3cbd6` and `c7334c0`, whose new tests were wrong.

CI was red on Windows from `b15fef1` to `4875d2d`, because `core/files` and
`errors/file_not_found` got the wording of Windows for a missing file. The CI
runs since the fix (`7566a8c`, `d0b1434`, `b0673f6`, `439b187`, `8a7b2ff`, `141398d`,
`9b114c8`, `38d3e53`, `2193d56`, `5261b08`, `9e55cd7`, `1276dde`, `aaf656b`, `6d57e98`, `3cf0f0a`, `dc87206`, `7e836e7`, `af08569`, `dfa41ac`, `669e1ed`, `925ac4d`, `e5e781e`, `6cf726f`, `0626850`, `7d68e1e`, `f7f79cb`, `a9257f9`) passed on Linux and Windows, also with `--always-collect`. macOS jobs were cancelled from `36ac39f` to `1cb5bf4` because
GitHub had no runner, so those runs count as failed. Since `4d9c92e` (`0.1.32`) they run again
and pass, also with `--always-collect`.

## Known limitations and issues

Verified on 2026-12-22:

- (2027-01-02) Results that need more memory than there is can still end the program with exit code 134
  instead of an error: a long range turned into a list, as in `(1..2147483000).toList()`, and
  `replaceAll` with long text. Wide fields of `String.format`, such as `%2000000000d`, work but
  need the memory for all characters. Single calls that `MAX_LENGTH` covers are refused.
- **Refused as unsupported:** most Java classes (for example `Timer`),
  `setProperty()` on objects of script classes, annotations that generate code other than `@Canonical`, `@Immutable`,
  `@ToString`, `@EqualsAndHashCode` and `@TupleConstructor` (for example `@Builder`), `type`/`method`/`arguments` of a missing member's exception,
  and what `docs/compatibility.md` lists (for example `StreamingJsonBuilder`,
  `Year`, `ChronoField`, `Clock`).
- **Static code runs like dynamic code.** `docs/compatibility.md` lists what can differ in
  code with `@CompileStatic` and in records, for example `NaN == NaN`.
- **Bridge to Java:** `docs/compatibility.md` lists what is refused, for example
  a GString that a closure returns to Java. A call or callback gets slower with the size
  of the collections that both sides share.
- **`@Field`** is refused in blocks, methods and the REPL; an assignment to a final field,
  a number for a `boolean` field, and some first values of static fields are refused too
  (`docs/compatibility.md`).
- **`?=` in static code** is refused where its two values have types that `?:` is
  refused for too, for example `Object x = null; x ?= 5`.
- **Slow on large collections:** `substring` and `indexOf` of a `StringBuilder`
  copy its text, `asImmutable()` copies the list, and `hashCode()` of a string is
  computed every time. The results are right.
- **Sorted maps are slower than before they were right:** a key is found by
  comparing it, in about 1.3 µs with 40,000 entries, and `map.sort()` of 40,000
  entries takes about 54 ms (17 ms in `439b187`, 886 ms before it).
- **How often `compareTo`, `equals` and `hashCode` of the script are called** by
  sorted maps and by comparing maps and sets differs from Java. The results are
  the same unless these methods have side effects.
- **Classes of views and iterators:** an entry of a `HashMap` always has the class
  `HashMap$Node`, but in Java it is a `HashMap$TreeNode` where many keys share a place;
  and the `keySet()` of an immutable map has the class of the one of a `LinkedHashMap`.
  Found on 2026-12-25, not fixed.
- **A closure of `subList(...).unique { }` that changes the list** is called more
  often than in Groovy before the same `ConcurrentModificationException`.
- **Refused, but an exception in Groovy:** `[x] as Set contains x` is reported as not
  supported here; Apache Groovy throws `MissingPropertyException` at run time.
- **Properties added through `metaClass`:** `Name.@x` works after adding a static `getX`
  (found on 2026-12-25), and the "Possible solutions" of a missing property do not name added
  ones (found on 2026-12-26). Not fixed.
- **Static initializers:** if they throw while `metaClass` is changed, the exception is thrown
  here, while Groovy goes on. Found on 2026-12-26, not fixed. A trait with a `static { }` block
  is refused.
- **Fields of traits:** if a trait has fields whose names only differ in the case of the first
  letter, such as `q` and `Q`, a string such as `"Q$q"` in the value of one has the text `Qnull`
  here, but the field is null in Groovy. Found on 2026-12-30, not fixed.
- **Properties of a class:** `package`, `record`, `modifiers`, `enumConstants`, `properties`,
  `methods` and other parts of reflection are refused. So are `superclass` and `interfaces` of
  library classes and arrays, whose classes above are only known in part here, and
  `superclass` of records.
- **`metaClass`, categories and other methods with the same name:** an added method and one of a
  category are used before those of Java classes from `--classpath`, and before static methods of
  Java that an object calls. One of a category for a `Class` is used before one that
  `metaClass.static` added. A static method that a class inherits and one of a category with the
  same name are refused if the class is called, as in `B.f(1)`.
  Added methods of a superclass or interface are not tried if the class itself has added ones
  with this name that do not fit. Found on 2026-12-28, not fixed.
- **Private methods:** if a subclass has a public one with the same name, method closures called
  by other code, inner classes, `++`, `--`, `for` and conditions use that instead of the private
  one, and so does the code of a trait if the class that implements it has one. `super.f(1)` and
  `[this]*.f(1)` find private methods that Groovy does not, and closures prefer one that fits
  better to a wider one of a subclass, and do not find private ones of a subclass. After an
  unrelated addition to the class or in `use`, `[this]*.p` reads the public getter. A script may
  have private and public methods with the same name, which Groovy's compiler rejects. Found on 2026-12-29, not fixed.
- **Methods added to a subclass:** the code of a class that implements a trait, and of inner
  classes, uses them before the declared ones, unlike Groovy: the interpreter does not know which
  methods came from the trait while they run. If the class has a `methodMissing` and a method with
  this name that does not fit, Groovy calls `methodMissing`, not the added one. If methods with the
  same name were added to a subclass and to a class above it, calls from the code of the superclass
  are refused. So are those with a cast to `Object`. Once an object has a `metaClass` of its own, added
  methods also replace private static ones in the code of the class. The code of a class that
  implements a trait calls its private method instead of an added one. A call of a private method
  of a superclass is refused if one that `metaClass` added to that fits better. Found on
  2026-12-29 and 2026-12-30, not fixed.
- **Closures in maps:** `map.f(1)` uses a method that `metaClass` added to a class or interface
  above that of the map, such as `Map` or `Object`, before the closure under the key `f`. Groovy
  does so too, unless the script used a map of the same class before the addition, for example in
  `[a: 1].size()`: then it calls the closure. Which classes were used is not known here, and
  calling the closure first would break scripts that add methods at the start, so this stays as
  it is. Measured on 2026-12-30. A method added to `Cloneable` is not found for maps.
- **Method closures:** `Name.&f` is refused where the method that Groovy finds is not certain:
  for traits, whose methods are only in the classes that use them here; for methods that
  `metaClass` or a category added, if the object is of a subclass or has a metaclass of its own;
  if `Class` has a method for the same arguments, such as `isInstance`; if the class of the object
  only replaces a part of the variants that default values make; and for library methods that are
  not in `shared.txt`. The message for `{ ... }.&call` names `call`, not `doCall`. With a variable
  number of parameters, `rcurry`, `ncurry` and `curry` with more arguments than parameters are
  refused. `maximumNumberOfParameters` can be too low for library interfaces, where only the
  methods in `shared.txt` count, and can differ after `metaClass` added methods with the name.
  In code of a superclass, `object.&f` calls its private `f` for an object of a subclass, where
  Groovy throws a `MissingMethodException`. Found on 2026-12-31 and 2027-01-02.
- **Suggestions:** "Possible solutions" also names private and protected methods of script classes,
  which Groovy leaves out. Found on 2027-01-02, not fixed.
- **Lists as arguments:** the items of a single list are not tried for methods that Groovy
  itself has, such as `x.hashCode([])`. Groovy calls them. So a category that has
  `replace(String self, String a, String b)` is used for `"$x".replace(['a', 'b'])`, but not in
  Groovy. Found on 2026-12-28, not fixed.
- **Setters added late:** the message for a property whose setter was added after the object got
  its metaclass names no property instead of a write-only one. Found on 2026-12-28, not fixed.
- **Categories and properties:** setting a property of a `GString` for which a category has a
  setter that takes a `String` throws a missing property here, but `argument type mismatch` in
  Groovy. A getter of a category that takes any object is not found for the script itself,
  neither as `name` nor as `this.name`. Found on 2026-12-27, not fixed.
- **Method references to a `GString`:** `"a$x".&trim` works here, but throws a missing method in
  Groovy. Found on 2026-12-27, not fixed.
- **Overriding methods:** a method that returns something incompatible with the one it
  replaces is accepted in some cases that Groovy's compiler rejects. Found on 2026-12-24, not
  fixed.
- **Static methods that are hidden:** `docs/compatibility.md` lists what still differs
  (`super.f()`, `this.&f`, traits, `metaClass`, the REPL) and what is refused. Also,
  `static toString()` without parameters is refused, but works in Groovy, and an enum with its
  own `static valueOf(String)` uses that one, while Groovy ignores it. Found on 2026-12-25.
- **Similarity to the source of OpenJDK (GPL):** a comparison on 2026-12-23 found that
  three functions of `crates/stdlib/src/time_format.rs` followed it closely. They were
  rewritten on 2026-12-24 without that source. A comparison with tag `jdk-27-ga` on the
  same day found nothing in `time_format.rs` that follows it, but `period_between` and
  `BitSet::reserve` followed it closely, and `until`, `minus`, `plus_days`, `plus_months`,
  `BitSet::copy` and `sort_short` partly. The maintainer chose to rewrite the first four,
  which is done (see the history). A second comparison at `2addac5` found that none of them
  follows it closely or partly any more; what is left of the similarity in `minus` and
  `BitSet::reserve` comes from behavior that must match. The other four stay
  as they are, because their similarity comes mostly from behavior that must match.
- Formatting always follows `en_US`; `File` follows Unix path rules, also on
  Windows (`docs/compatibility.md` lists all known differences).
- macOS is only tested by `macos.yml`, and only when GitHub has a machine; without one, the job is
  cancelled after 15 minutes. Since 2027-01-02 it is an Intel machine (`macos-15-intel`), no longer
  Apple silicon. GitHub will retire this image in 2027. There is no program for macOS to download.

## Technical decisions

Recorded in `docs/adr`: hand-written parser (0001), tree-walking interpreter
before any bytecode (0002), handle-based heap with mark-sweep GC at safepoints
(0003), Java's value types kept distinct (0004), single-threaded (0005),
licenses and the name (0006), move to register bytecode in parts
(0007), a JVM in its own process for Java libraries (0008). Decisions taken during development:

- **Unsupported, never wrong.** Where Groovy's exact behavior is not
  reproduced, the feature is refused (for example Java-rejected format flags,
  constructing format exceptions, packages whose classes could hide default
  imports).
- **Static code is checked, not compiled.** Of 54 conformance scripts that Groovy also
  compiles statically, about ten printed something else then. Overloads and `?:` with
  numbers matter most, so scripts with static code are refused there
  (`check_static_code`, `unified`); the rest is documented.
- **`toString` of `@ToString`, `@Canonical` and `@Immutable` has one writer**
  (`transform/to_string.rs`). Groovy shows the properties, then those that only have a
  getter, then fields, and calls a getter once for each check and for the text.
- **`@Canonical` is its three parts with their default arguments.** `transform/equality.rs` and
  `transform/tuple.rs` write the members for it and for `@EqualsAndHashCode` and
  `@TupleConstructor`; `transform/arguments.rs` reads the arguments of all three. The parts
  that a class names come first, and `@Canonical` adds what is still missing. A second
  constructor for a map of names follows rules of Groovy that were measured, not guessed.
- **Records become classes** in `transform.rs`, like `@Canonical`, but keep a mark
  (`Definition::is_record`), because they have no methods of `GroovyObject`. Their components are public
  final fields, because records have no getters; only an own accessor adds one.
- **Every case must pass** unless listed in `pending.txt`, so a case cannot
  fall back to "unsupported" unnoticed (`docs/roadmap.md`).
- **One JVM records all cases**; it resets metaclasses, locale and time zone
  between scripts, and since `b15fef1` empties its working directory before
  each script. rustgroovy runs each case in a new empty directory.
- **JSON of objects takes its properties from `Host::properties`.** `stdlib` does not know the
  classes of the script, so `Interpreter::list_properties` gives names and values in Groovy's
  order: public fields of superclasses, own fields, then the other getters by name. The order
  was measured. Where a static member or a getter that is not public shares a name, it is
  refused. `Field::is_from_trait` exists only for this order.
- **`methods.txt` is edited by section.** Regenerating it reorders the
  methods Groovy adds, which changes "Possible solutions" order, so only
  sections for new classes are copied in (`crates/runtime/data/methods.groovy`).
- **`Class.&name` chooses among the methods of its class** (`crates/interp/src/pointer.rs`), not
  among those of the object, which only replaces them. The first attempt takes all arguments for a
  static method, but methods for objects compete in it and make it fail if they fit better. Groovy
  also hides a `MissingMethodException` from inside the static method. Whether the class has such
  a method for its objects is decided when the closure is made (`ClosureKind::Method`). For
  library classes, `shared.txt` lists by name and number of parameters what is the same for all
  known subclasses; 29,413 calls in Groovy confirmed it.
- **Text is `en_US`**, matching the recorder rather than the system locale.
- **JSON is ported from the Groovy 6.0.1 source** (`JsonParserCharArray`,
  `JsonOutput`, `JsonLexer`, `JsonBuilder`/`JsonDelegate`) rather than
  written from the JSON specification, so accepted input, number classes and
  error messages match. Error paths that were not ported are refused as
  unsupported. No JSON crate was added.
- **`java.time` follows OpenJDK 27**, including its oddities (adding `HALF_DAYS`
  to a `LocalDateTime` counts 256 of them as a day). A `DateTimeFormatter` is
  kept as its pattern and compiled at each use. Names are those of `en_US`.
  No date crate was added for it.
- **The name of the system's time zone comes from `iana-time-zone`** (`crates/runtime/src/zone.rs`,
  `of_system`), because the standard library does not know it and asking Windows needs unsafe
  code. It replaced `chrono` on 2026-12-31, which only knew the offset; the user approved it.
  `now()` uses the clock of the standard library. Except on Windows, the variable `TZ` comes
  first and is read as Java reads it.
- **The time zones are part of the program** (`crates/runtime/data/zones.txt`, 145 KB, tz database
  2026e). `zones.groovy` writes the file from what Java reports, like `methods.txt`, so the
  offsets are those that Apache Groovy uses. The user chose this on 2026-12-31 over
  `chrono-tz`, whose last version was from July 2025, and over the files of the system,
  which Windows does not have. `TimeZone` in Java differs from `ZoneId` before 1900, and after
  2100 in `Africa/Windhoek`, `Asia/Gaza` and `Asia/Hebron`; the file has the offsets of `ZoneId`.
  `Zone::of_time_zone` applies the rules of `TimeZone`, except after 2100 in the last two.
  Eleven names, such as `America/Vancouver` and `Europe/Dublin`, also have the only offset for
  which date formats write the second short name, because there Java does not go by daylight
  saving time.
- **Classes of `java.time` with a zone are in `crates/stdlib/src/zoned.rs`.** Getters, `with…`
  and `truncatedTo` run on the local date and time, and the result gets its offset again. The
  behavior was measured with Groovy, not taken from OpenJDK (GPL).
- **`Date`, `TimeZone` and `SimpleDateFormat` are values of `Time`** and use the calendar of
  `calendar.rs`, which is the Julian one before 1582-10-15, unlike `java.time`. The behavior
  was measured, not taken from OpenJDK, whose license (GPL) does not fit. The default time zone
  is in the `Heap`, because writing the text of a `Date` needs it.
- **A `Calendar` keeps its time and, only after `set` or `clear`, its fields**
  (`crates/runtime/src/gregorian.rs`; its methods are in `crates/stdlib/src/calendar.rs`). Each
  field knows how recently it was set, because Java lets the latest ones decide the day and the
  hour. Which methods of Java complete the fields matters for what the next `set` does, so
  `calendar.rs` has `look` for those that do not. The rules were measured with Groovy, not taken
  from OpenJDK (GPL); where a measured rule did not fit all cases, the call is refused.
- **With `--classpath`, these classes stay in Java** (`Class::is_left_to_java`), as before they
  existed here, so that Java code gets real ones. `ParseException` does too, because its
  `errorOffset` is not known here. So do `Instant`, `ZoneId`, `ZonedDateTime` and
  `OffsetDateTime`; calls that mix them with `LocalDate` and the like are refused.
- **Conformance cases run with `TZ=UTC`** (`subject.rs`), the zone of the recorded results.
- **A property with exactly one setter converts the value first**, also from
  `double` to `BigDecimal` (`0.1d` becomes `0.1`, but `setX(0.1d)` keeps the
  exact value). With several setters nothing is converted, as in Groovy.
- **Exceptions have method tables of their own** in `methods.txt` where Groovy
  finds more on them than on `Throwable`, so their other getters are refused
  as unsupported instead of reported as missing. A `MissingPropertyException`
  thrown by the interpreter keeps the name as a third field.
- **`RoundingMode` and `Locale` constants are `Object::Time` values**, like the
  enums of `java.time`. Only the three locales that format like `en_US` exist.
- **`target ?= value` becomes `target = target ?: value`** in `sema`, as in Groovy, so
  `a().x ?= b` calls `a()` twice and always sets `x`. Only `a[i] ?= b` evaluates `a` and
  `i` once (`ExprKind::ElvisPlace`).
- **A variable with `@Field` is a global with a class** (`Program::fields`), because
  scripts have no `binding` here that could tell them apart. The class is never primitive:
  in Groovy 6.0.1 `@Field int x` is null. The first values run as a body of their own
  before the statements (`Program::initializer`), and `Scope::fields` keeps the names that
  later variables cannot have.
- **A name with a capital letter is another spelling only for reading**
  (`other_spelling`): `file.Name` finds `getName()`, but `file.Name = x` finds nothing.
- **Static initializers run where a static member is used**, as in Java: `static_value`,
  `set_static`, `run_method` for static methods, and `construct`. Each initializes the class
  that declares the member. Looking something up in a class does not run them; only adding to
  its `metaClass` does.
- **A property that `metaClass` added is also read as `Abc`**, even if the class has a field
  `Abc` itself (`read_added`). A getter that was added makes a property that cannot be set
  (`has_added_getter`), unless the class has a field or a single setter for it. If a property
  cannot be set, closures and inner classes try the next object, as for a missing one
  (`is_not_writable`).
- **The right side of `a().x = b()` is evaluated before `a()`**, as in Groovy.
- **A sub list is a view** (`Object::SubList`): it keeps its `ArrayList` and the
  number of changes it knows about, and every use after another change throws
  `ConcurrentModificationException`. All changes of lists go through
  `Heap::items_mut` and `Heap::splice`, which work for both.
- **`BitSet` grows in the steps of Java**, because `size()` and `~` show its
  capacity. `and`, `or` and `xor` are Groovy's, which leave the receiver alone.
- **Speed is guarded by comparing sizes, not by time limits.**
  `crates/interp/tests/growth.rs` times an operation on a small and on a large
  collection in the same process, so slow CI machines do not make it fail.
- **Texts and the order of hash and sorted maps are shared** (`Rc`), so that
  going through them starts without a copy. `Table` forgets the order of a
  `HashMap` with every change.
- **`Class::TreeSet` is not found by its name.** It is what Groovy makes from parts of the keys
  of a `TreeMap`, and has only a part of the methods. If scripts found it, `new TreeSet(...)`
  with `--classpath` would no longer make the class of Java with all methods. `extends`, `==`
  of classes and the bridge treat both as the same class. Both sides have a copy of one made
  here, while one made by Java stays there.
- **Sorted maps only compare their keys**, like `TreeMap`; `hashCode` and `equals`
  are never used to find one. `find_key` in `crates/runtime/src/equality.rs` is the
  single place for that. Keys that Java could not cast are refused.
- **Whatever compares values keeps them.** `==`, `in`, `<=>` and `switch` put the
  operands on the stack, and `equality.rs` keeps the items it goes through,
  because `equals`, `hashCode` and `compareTo` of the script can trigger a
  collection.
- **The order of a `HashMap` follows the bucket count of Java 27**, which depends
  on how the map was made: `Table::reserve_like_java` does what `putAll` does on
  an empty map, and `insert` doubles the buckets.
- `clippy.toml` ignores interior mutability of `Definition`, because classes are
  keys of maps and compare by identity.
- **Release builds use `lto = "fat"` and `codegen-units = 1`**, which take about
  25 instead of 12 s to build. Unrelated changes can still move timings by a few
  percent through code layout; benchmarks are compared on the same machine. CI
  only tests debug builds.
- **Lookups of script methods are kept** in `Interpreter::methods`, by class,
  name, whether only static ones count, and the class whose code asks, which
  decides about private methods. Classes do not change while a script runs;
  what `metaClass` and categories add is looked up before and is not kept.
  Names without a method are not kept, since scripts can make up any number.
- **A method without variants that accepts the arguments is not chosen** by
  distance (`only_variant`). Null goes the long way, as a cast can decide there.
- **Methods of the library are looked up by name** through `Members::named`, whose
  index is made per class at its first use. Indexing all 16,000 methods at the
  start took 3 ms. Every call of a script method asks for them, so nothing may go
  through the whole list there.
- **Bytecode is made on first use**, per body: `sema` numbers the bodies
  (`hir::Body::number`), and `Interpreter::codes` has a place for each. The
  compiler keeps the left operand in its own register only if the right side
  could change a local variable (`changes_locals`); new kinds of expressions
  count as changing them unless listed there.
- **The machine writes whole numbers directly into registers.** Putting a `Value`
  together elsewhere and copying it made the loop benchmark a third slower.
  Benchmarks are steady when pinned to a
  core: `taskset -c 2 cargo speed`.
- **Faults go to handlers that `Try` registers**, and `finally` has one copy that a
  register tells where to go on. Copies for every way out, as `javac` makes them,
  would grow with each nested `try`. No `catch` or `finally` runs for something
  unsupported, as before.
- **Code with more than 65,535 registers is refused as unsupported.** Java refuses
  methods of that size too.

- **A call site remembers one found method** (`Site::found`), with the class of
  the object and of the calling code. It is not used while a category is active
  or once anything was added through `metaClass`; then calls take the general
  way, which is slower and uses the native stack. Methods with variants, with
  the name of a library method or in classes that share variables always do.
- **A place that uses a property remembers it the same way** (`Property::found`).
  `Interpreter::readable` and `writable` must decide in the same order as
  `read_member` and `write_member`, which stay the rule for everything else.

- **An array type is a class of its own** (`Class::array_of`, `Class::element`).
  Arrays of primitives and of objects share `Object::Array`, but only the latter are
  `Object[]`: `Value::is_array` asks for both, `is(heap, Class::ObjectArray)` for the
  second. Setting an item (`array_item`) converts less than an assignment to a
  variable, like Groovy. `get_at` and `put_at` have a short path for arrays.

## Next steps

- Check CI after every push.
- First release `0.1.0`, as planned with the maintainer on 2026-12-23, who approves
  each step before it starts:
  1. Version, name decision, release notes, licenses — done
  2. `.github/workflows/release.yml` — done (`7d68e1e`). A tag builds and tests the
     program for Linux and Windows and makes a draft release; started by hand, it only
     builds and tests.
  3. Release notes and a download section in the README — done. Published
     as `v0.1.0`.
  4. crates.io — done. The eleven crates are published as `0.1.4` since 2026-12-24 under
     the name `rustgroovy`, chosen by the maintainer (0006).
- Package 3, chosen by the maintainer on 2026-12-24, then `0.1.4`. Each step needs approval:
  1. `@EqualsAndHashCode` and `@TupleConstructor` — done
  2. `MissingFieldException` for `object.@x`, and the message of a failed cast of a
     `GString` — done
  3. `toJson` for objects of script classes and dates, and `JsonGenerator` — done
  4. Release `0.1.4` — done
- Release `0.1.5` — done
- Release `0.1.6` — done
- Release `0.1.7` — done
- Release `0.1.8` — done
- Release `0.1.9` — done
- Release `0.1.10` — done
- Release `0.1.11` — done
- Release `0.1.12` — done
- Release `0.1.13` — done
- Release `0.1.14` — done
- Release `0.1.15` — done
- Release `0.1.16` — done
- Release `0.1.17` — done
- Release `0.1.18` — done
- Release `0.1.19` — done
- Release `0.1.20` — done
- Release `0.1.21` — done
- Release `0.1.22` — done
- Release `0.1.23` — done
- Release `0.1.24` — done
- Release `0.1.25` — done
- Release `0.1.26` — done
- Release `0.1.27` — done
- Release `0.1.28` — done
- Release `0.1.29` — done
- Release `0.1.30` — done
- Release `0.1.31` — done
- Release `0.1.32` — done
- Release `0.1.33` — done
- Release `0.1.34` — done
- Release `0.1.35` — done
- Release `0.1.36` — done. `version` in `web/src/data/site.ts` and the pages that name `0.1.35` are
  not published yet.
- Open issues listed under known limitations.

## Development history

Newest first. Dates and hashes are from `git log`.

- **2027-01-02** — Published `0.1.36` on GitHub and, from the same tag `v0.1.36`, on crates.io.
  CI passed on Linux and Windows first (`188de25`), and `macos.yml` passed on an Intel machine, so
  the README names `0.1.36` for macOS. The files of the draft were tried: both programs passed 253
  of 253 cases, the one for Windows only in the workflow. The program installed from crates.io
  passed 253 of 253 cases, also with `--always-collect`, and a small program that uses the library
  works.
- **2027-01-02** — Prepared version `0.1.36`: the version number, also of the ten parts, and the
  release notes. No code changed. On Linux: fmt, clippy and `cargo doc` clean, 132 tests passed,
  253 of 253 cases passed with the debug and the release build, also with `--always-collect` and
  with Java 17, `cargo conformance verify` found no stale record, and `cargo publish --workspace
  --dry-run` built all eleven crates.
- **2027-01-02** — `Class.&name` is fast again. `0.1.35` looked for a static method first and
  built the whole message of the `MissingMethodException`, with its suggestions, before it tried
  the method of the object. That took about 110 µs for each call of a method of a script class, and
  it ran the `toString` of the arguments, which could print something that Groovy does not. Now
  `call_static` returns `None` when nothing fits, and the message is only built if the object has
  no such method either. For library classes the first attempt is left out where no static method
  is possible (`has_no_static`), and `statics.txt` and `shared.txt` are indexed by name. Such a
  call of a script class takes about 1 µs now. Built like the program from crates.io, without link
  time optimization, calls of `String.&length` in a loop take 1.18 times as long as in `0.1.34`
  (1.7 times in `0.1.35`), and calls of static methods 1.05 times. New: the benchmark `pointers` in
  `crates/cli/benches/speed` and `codspeed.yml`, and lines in `objects/unbound_methods`. Checks:
  formatter, clippy and docs without warnings, 132 tests, 253 of 253 cases (debug, release,
  `--always-collect`), the 11 `jvm` cases with Java 17, `verify` without differences, and no
  different result in 2,500 random scripts, 664 of which Groovy itself did not compile.
- **2027-01-02** — Published `0.1.35` on GitHub and, from the same tag `v0.1.35`, on crates.io.
  CI passed on Linux and Windows first (`7645755`), and `macos.yml` passed on an Intel machine, so
  the README names `0.1.35` for macOS. The files of the draft were tried: both programs passed 253
  of 253 cases, the one for Windows only in the workflow. The program installed from crates.io
  passed 253 of 253 cases, also with `--always-collect`, and a small program that uses the library
  works. The website offers `0.1.35` (`46d4b86` in its repository), also for macOS.
- **2027-01-02** — Prepared version `0.1.35`: the version number, also of the ten parts, and the
  release notes. No code changed. On Linux: fmt, clippy and `cargo doc` clean, 132 tests passed,
  253 of 253 cases passed with the debug and the release build, also with `--always-collect` and
  with Java 17, `cargo conformance verify` found no stale record, and `cargo publish --workspace
  --dry-run` built all eleven crates.
- **2027-01-02** — `Class.&name` calls methods of objects with the object as the first argument, as
  in `shapes.collect(Shape.&area)`, `names.sort(String.&length)` or `Shape::area`. Before, script
  classes threw a `MissingMethodException`. Also corrected: static methods take their arguments
  from a single list, `Object.&toUpperCase` and `Collection.&get` no longer find what only the
  class of the object has (refused now), and `maximumNumberOfParameters` is right for
  `Integer.&parseInt`, `Math.&max` and `List.&size`, which also lets
  `map.sort(Map.Entry.&getValue)` work. Some library methods that worked by chance, such as
  `Number.&plus`, are refused. New: `crates/interp/src/pointer.rs`, `crates/runtime/data/shared.txt`
  and the case `objects/unbound_methods`; four lines in `jvm/objects`. Checks: formatter, clippy
  and docs without warnings, 132 tests, 253 of 253 cases (debug, release, `--always-collect`), the
  11 `jvm` cases with Java 17, `verify` without differences; 3,500 random scripts with classes
  and overloads, 946 of which Groovy itself did not compile, had no different result, and about
  3 % of their calls were refused. Measured
  with the programs from crates.io, `0.1.35` takes 1.7 times as long as `0.1.34` for a script that
  mostly calls `String.&length`, and 1.25 times for one that calls `object.&f` and `Name.&f` of a
  script class in a loop.
- **2027-01-02** — Published `0.1.34` on GitHub and, from the same tag `v0.1.34`, on crates.io.
  CI passed on Linux and Windows first (`8bdd1df`), and `macos.yml` passed on an Intel machine, so
  the README names `0.1.34` for macOS. The files of the draft were tried: both programs passed 252
  of 252 cases, the one for Windows only in the workflow. The program installed from crates.io
  passed 252 of 252 cases, also with `--always-collect`, and a small program that uses the library
  works. The website offers `0.1.34` (`d583612` in its repository), also for macOS. The measured
  times there are still those of `0.1.32`.

- **2027-01-02** — Prepared version `0.1.34`: the version number, also of the ten parts, and the
  release notes. No code changed. On Linux: fmt, clippy and `cargo doc` clean, 132 tests passed,
  252 of 252 cases passed with the debug and the release build, also with `--always-collect` and
  with Java 17, `cargo conformance verify` found no stale record, and `cargo publish --workspace
  --dry-run` built all eleven crates.

- **2027-01-02** — The macOS tests have their own workflow, `macos.yml`, so that a missing machine
  no longer makes CI fail (issue 4). GitHub has too few macOS machines: since 2026-12-17, 183 of
  192 jobs on `macos-latest` (arm64) were cancelled without one. `macos-15-intel` is not reliable
  either: of four jobs, two got a machine, after 3 seconds and 8 minutes, and two were cancelled.
  The second one that ran passed all tests and 252 of 252 cases, also with `--always-collect`, with
  the code of `20c7bc3`. In the first, `objects/property_sites` exceeded the time limit of 10 s: it
  runs into a stack overflow on purpose, which takes 5 s in the debug build even on the
  maintainer's computer. The limit in `crates/conformance/src/subject.rs` is now 30 s.

  `oracle.yml` now uses Java 27 instead of 25. With 25, `core/instants` and `core/zoned_formats`,
  which are new in `0.1.33` and recorded with Java 27, counted as stale. With 27, all 252 records
  agree.

- **2027-01-02** — Huge lists and strings are refused instead of crashing the program or keeping
  it busy (issues 2 and 3). `[1, 2, 3] * 715827882` asked for 34 GB and ended
  with exit code 134; `padLeft`, `padRight`, `center` and `text * n` built up to 2 GB of text. The
  limit that `new int[n]` already had, 134,217,728 items, is now `MAX_LENGTH` in
  `crates/runtime/src/heap.rs` and holds for all of them. What exceeds it is "not supported yet"
  with exit code 3, because Apache Groovy throws an `OutOfMemoryError` or succeeds, depending on
  the memory of the JVM. Results between this limit and 2,147,483,647 worked before if there was
  enough memory and are refused now. `'' * n` no longer loops `n` times. Tests: seven scripts in
  `crates/interp/tests/run.rs`, one line in `core/string_methods`. Checked on Linux: fmt, clippy,
  132 tests, 252 of 252 cases (debug, release, `--always-collect`), `verify` without differences.

- **2026-12-31** — Published `0.1.33` on GitHub and, from the same tag `v0.1.33`, on crates.io.
  CI passed on Linux and Windows first (`60f392d`); its macOS job was still waiting for a runner.
  The files of the draft were tried: both programs passed 252 of 252 cases, the one for Windows
  only in the workflow. The program installed from crates.io passed 252 of 252 cases, also with
  `--always-collect`, and a small program that uses the library works. The website offers
  `0.1.33` and no longer lists `Date` and time zones as missing (`717245b` in its repository). It
  still names `0.1.32` for the tests on macOS and the measured times, which were not repeated.

- **2026-12-31** — CI of `c7334c0` failed on Windows, where 250 of 252 cases passed:
  `core/calendar_fields` and `core/zoned_date_times` printed the name of the system's time zone.
  Windows ignores `TZ`, and there the name for UTC is `Etc/UTC` instead of `UTC`. The two cases no
  longer print it. No code changed. Which name Java uses on such a Windows system was not checked.

- **2026-12-31** — Prepared version `0.1.33`: the version number, also of the ten parts, and the
  release notes, whose examples were tried with `0.1.32`, this version and Groovy. No code
  changed. On Linux: fmt, clippy and `cargo doc` clean, 132 tests passed, 252 of 252 cases passed
  with the debug and the release build, also with `--always-collect` and with Java 17, `cargo
  conformance verify` found no stale record, and `cargo publish --workspace --dry-run` built all
  eleven crates.

- **2026-12-31** — Dates with time zones, step 4 of 4: `Calendar` and `GregorianCalendar` with
  the methods that Groovy adds (`calendar[YEAR]`, `set(year: 2024)`, `copyWith`, `clearTime`,
  `upto`, `calendar - calendar`, `format`, `toZonedDateTime` and so on), `date[Calendar.YEAR]`
  and `date.toCalendar()`, and `Date` and `Calendar` in JSON with `dateFormat` and `timezone` of
  `JsonGenerator.Options`. New files: `gregorian.rs` in `runtime` and `calendar.rs` in `stdlib`.
  Static fields can now be read through an object, as in `calendar.YEAR` or `localDate.MIN`; the
  latter failed with a wrong exception before, also in released versions. The three new cases are
  `core/calendars`, `core/calendar_fields` and `core/json_dates`. Besides them, about 47,000
  random scripts were run with Groovy and rustgroovy, and about 280,000 offsets of 632 zones were
  compared; none gives another result now. Found that way: `date - date` was wrong for years
  before 1, where Groovy ignores the era (now refused), fields that lead to the other side of
  October 1582, and numbers that overflow in Java (refused too). `docs/compatibility.md` lists
  what is refused, for example the text and hash code of a `Calendar`. fmt, clippy, 132 tests
  and all 252 cases pass, also with `--always-collect` and with the release build. Not tried on
  Windows and macOS. All four steps are done; the changes of the next version
  must mention that `now()` reads `TZ` like Java.

- **2026-12-31** — Dates with time zones, step 3 of 4: `Instant`, `ZoneId`, `ZoneOffset`,
  `ZonedDateTime` and `OffsetDateTime` with the methods that Groovy adds, `now(zone)` for all of
  `java.time`, and the conversions between them, `LocalDateTime`, `Date` and `TimeZone`.
  `DateTimeFormatter` got the letters `V z O X x Z`, `withZone`, and the constants with an offset
  or zone, which it also reads. `Instant` works in `toJson`, and all but `ZoneId` as properties of
  `@Immutable` classes, as in Groovy. New file: `zoned.rs` in `stdlib`. The six new cases are
  `core/instants`, `core/zone_ids`, `core/zoned_date_times`, `core/offset_date_times`,
  `core/zoned_formats` and `errors/zone_unknown`. Besides them, about 30,000 expressions were run
  with Groovy and rustgroovy, among them 12,000 random ones around changes of the clock, and none
  gave another result; about 1,300 were refused. Found that way: an overflow for years that are
  far away, also in `toDate()`. The list of zones that date formats name by their offset became a
  part of `zones.txt`. With `--classpath`, a call such as `localDateTime.atZone(zone)` with a zone
  from Java is now refused; before, also in released versions, it failed with a
  `MissingMethodException` that Groovy does not throw. fmt, clippy, 132 tests and all 249 cases
  pass, also with `--always-collect` and with the release build. Not tried on Windows and macOS.
  Next: step 4, `Calendar` and dates in JSON.

- **2026-12-31** — Dates with time zones, step 2 of 4: `java.util.Date`, `TimeZone` and
  `SimpleDateFormat` with the methods that Groovy adds, such as `date + 1`, `date.format('yyyy')`,
  `Date.parse(pattern, text)`, `copyWith`, `upto` and ranges, and `toDate()` for `LocalDate`,
  `LocalTime` and `LocalDateTime`. New files: `date.rs` and `date_format.rs` in `stdlib`,
  `calendar.rs` in `runtime`, where `zone.rs` and `zones.txt` moved to. `iana-time-zone` replaces
  `chrono`. `now()` now reads `TZ` like Java does: `GMT+3` is ahead of UTC and an unknown name
  means GMT, which the changes of the next version must mention. The five new cases are
  `core/util_dates`, `core/time_zones`, `core/simple_date_format`, `core/date_parsing` and
  `errors/date_unparseable_java`. Besides them, random dates gave the same as Groovy in 15 time
  zones (about 21,700 lines each), as did about 3,300 texts to read in each of four; offsets and
  calendar fields were compared for 632 zones. Found that way: Java names nine zones of Canada
  and Dublin by their offset in a date format, but not in `Date.toString()`
  (`Zone::is_named_by_offset`), and hours beyond a day in October 1582 follow no simple rule, so
  they are refused. The tests that used `Date` as an example of an unsupported type now use
  `Timer`. `docs/compatibility.md` lists what is refused. fmt, clippy, all tests and all 243
  cases pass, also with `--always-collect`. Not tried on Windows and macOS. Next: step 3,
  `Instant`, `ZoneId`, `ZonedDateTime`, `OffsetDateTime` and `now(zone)`, then step 4,
  `Calendar` and dates in JSON.

- **2026-12-31** — Dates with time zones, step 1 of 4: `zone.rs` in `stdlib` reads the 604 time
  zones of Java from `zones.txt` and gives the offset at a time, the offsets for a local time that
  a clock shows once, twice or never, and the short names such as `CET`. Scripts cannot use it
  yet, so `Date` and `ZoneId` are still refused. All zones gave the same as Java 27.0.1.1 in
  1,130,506 comparisons: around each change, at 400 random times for each zone, and in years up
  to 999,999,998. Three unit tests keep samples of that. The name of the zone of the system is
  still open: `chrono` only knows its offset. The next steps are `Date` with `SimpleDateFormat`
  and `TimeZone`, then `Instant`, `ZoneId`, `ZonedDateTime` and `OffsetDateTime`, then `Calendar`
  and dates in JSON. `cargo fmt`, clippy, 132 tests and all 238 conformance cases pass, also with
  `--always-collect`. The release build and Windows were not tried.

- **2026-12-31** — Website, in its own repository in `web/`: `overrides` in `web/package.json` give
  `svgo`, which Astro brings in, newer versions of `css-select`, `css-what` and `domutils`, because
  GitHub reported 9 security problems in the last two and `svgo` 4.1.0, the newest version, still
  asks for the old ones. Remove the overrides once `svgo` asks for `css-select` 7 itself. `npm
  audit` finds nothing now, the built site is identical to the one before, and `svgo` gives the
  same result for a test image; the site itself does not use `svgo`. No code of the project
  changed, so its checks were not run for this.

- **2026-12-31** — Being found by search engines. Search Console showed 2 impressions, no clicks
  and 5 indexed pages after five days, and no error on the site: 8 pages were not crawled yet, one
  was crawled but not indexed, and one was the `noindex` page at `/docs/` that the menu linked to.
  In `web/` (its own repository, live as `c580cea`): three docs pages in four languages answer
  what people search for (`without-java`, `ci-and-docker`, `startup-time`); each docs page has a
  long `title` for the heading and the browser and a short `label` for the menu; `web/vercel.json`
  redirects `/docs/` and addresses without the last slash, and replaces the page that redirected.
  The redirects only work on Vercel; they and all 64 pages were tried on the live site. In this
  repository:
  `homepage` in `crates/cli/Cargo.toml`, shown on crates.io from the next release on, and a link
  to the docs at the end of the notes that `release.yml` writes. The times in `startup-time` are
  medians of 21 runs with Groovy 6.0.1 on Java 27.0.1; they show that most of the start of a short
  Groovy script is the compiler and the classes of Groovy, not the JVM. The Docker example and the
  shell commands of the CI example ran in containers; the GitHub workflow itself did not run.
  `npm run build` reports no errors, no internal link is broken, and all 64 pages of the sitemap
  fit widths of 320 to 1280 pixels in Chromium. No native speaker has checked the translations.
  No Rust code changed, so the tests were not run for this.

- **2026-12-31** — Website, in its own repository in `web/`: the blog and its feed are also in
  Turkish, German and Spanish, so every page has all four languages. The posts are in
  `web/src/content/blog/<language>`, and a new post needs all four files: the build fails if one
  is missing or its code differs. Only `llms.txt` and `llms-full.txt` stay in English. The
  English addresses and the English feed are the same as before. An AI agent wrote the
  translations; no native speaker has checked them. `npm run build` reports no errors, no
  internal link is broken, and all 52 pages of the sitemap fit widths of 320 to 1280 pixels in
  Chromium. It is live (`b05dd83` in that repository), and all 52 pages load in the right
  language. No code of the project changed, so its checks were not run for this.

- **2026-12-31** — Website, in its own repository in `web/`: the home page and the docs are also in
  Turkish, German and Spanish, below `/tr/`, `/de/` and `/es/`; the English addresses stay the
  same. The texts of the home page, the menu and the footer are in `web/src/i18n`, one file for
  each language, and the docs in `web/src/content/docs/<language>`. A change of an English page
  needs the same change in the other three: the build fails if a page is missing or its code
  differs, but does not notice other text that is out of date. The blog, the feed, `llms.txt` and
  `llms-full.txt` are only in English. Search engines find the languages through `hreflang` and
  the sitemap. An AI agent wrote the translations; no native speaker has checked them. `npm run
  build` reports no errors, no internal link or anchor is broken, and 38 of the 40 pages were
  tried in Chromium and fit widths of 320 to 1280 pixels, with the language menu open. It is live
  (`a1a8d10` in that repository), and all 40 pages of the sitemap load. No code of the project
  changed, so its checks were not run for this.

- **2026-12-31** — The macOS job of CI ran again, for the first time since `36ac39f`: `cargo test`
  and 238 of 238 cases passed at `4d9c92e` (`0.1.32`) and `3a87044`, also with
  `--always-collect`. The README says so now. Only documentation changed.

- **2026-12-31** — Published `0.1.32` on GitHub and, from the same tag `v0.1.32`, on crates.io.
  The files of the draft were tried first: both programs passed 238 of 238 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 238 of 238 cases,
  also with `--always-collect`, and a small program that uses the library works. The website is
  set to offer `0.1.32` too.

- **2026-12-31** — Prepared version `0.1.32`: the version number, also of the ten parts, and the
  release notes, whose examples were tried with `0.1.31`, this version and Groovy. No code
  changed. On Linux: fmt, clippy and `cargo doc` clean, 129 tests passed, 238 of 238 cases passed
  with the debug and the release build, also with `--always-collect` and with Java 17, `cargo
  conformance verify` found no stale record, and `cargo publish --workspace --dry-run` built all
  eleven crates.

- **2026-12-31** — Method closures of objects and classes of the script, such as `object.&f` and
  `Name.&f`, know how many parameters the method has; the count was always 0. So
  `object.&f.curry(1)` works instead of throwing an `IllegalArgumentException`, a method with two
  parameters gets the key and the value of map entries (`map.collect(object.&pair)`), and one with
  a single parameter can be the key for `sort`, `max` and `min`. As in Groovy, the count is the
  most that a method with the name has, also an inherited one or one that `metaClass` added
  (`pointed_methods` in `object.rs`, `added_param_count` in `meta.rs`). Currying that is not
  implemented for a variable number of parameters is refused instead of giving a wrong order.
  Added the case `objects/method_closures`. On Linux: fmt, clippy and `cargo doc` clean, 129 tests
  passed, 238 of 238 cases passed with the debug and the release build, also with
  `--always-collect` and with Java 17, and `cargo conformance verify` found no stale record.
  Making 200,000 such closures takes 6 to 12 ms longer than in `0.1.31`, and 20 ms if `metaClass`
  added a method to the class. Passed on Linux and Windows in CI (`1cb5bf4`).

- **2026-12-31** — Curried closures and method closures in a map only count as methods if they take
  the arguments, as other closures already did. Otherwise the exception names the map, and
  `map.with { f('a') }` goes on to a function `f` of the script. Composed closures and those from
  `memoize` and `trampoline` are not checked, as in Groovy. Closures in properties of objects now
  use the same code (`try_closure` in `call.rs`): the message for `object.p('a')` with such a
  closure listed values that were not arguments, and for a composed one it names the closure now.
  Extended the case `objects/map_closures`. On Linux: fmt, clippy and `cargo doc` clean, 129 tests
  passed, 237 of 237 cases passed with the debug and the release build, also with
  `--always-collect` and with Java 17, and `cargo conformance verify` found no stale record.
  Loops of such calls are as fast as in `0.1.31`. Passed on Linux and Windows in CI
  (`55971db`).

- **2026-12-30** — Published `0.1.31` on GitHub and, from the same tag `v0.1.31`, on crates.io.
  The files of the draft were tried first: both programs passed 237 of 237 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 237 of 237 cases,
  and a small program that uses the library works. The website is set to offer `0.1.31` too.
  Only documentation changed.

- **2026-12-30** — Prepared version `0.1.31`: the version number, also of the ten parts, and the
  release notes, whose examples were tried with `0.1.30`, this version and Groovy. No code
  changed. On Linux: fmt, clippy and `cargo doc` clean, 129 tests passed, 237 of 237 cases passed
  with the debug and the release build, also with `--always-collect` and with Java 17, `cargo
  conformance verify` found no stale record, and `cargo publish --workspace --dry-run` built all
  eleven crates.

- **2026-12-30** — The fields of traits get their first values when they do in Groovy, for static
  and other fields: after the fields and the initializers of the class, so that an initializer
  sees null and what it assigns is replaced. Traits come in reverse, and each before those that it
  extends. The final fields of a trait come first, ordered by name; static ones are in reverse,
  between the static fields and the blocks of the class, or before the constants of an enum. The
  same order of traits decides which method a class gets: with `trait C extends A`, a class that
  `implements C, A` now has the method of `A`, and a trait that `extends A implements B` prefers
  `A`. Before, these scripts gave other results without an error. The parser puts the trait after
  `extends` last, `traits.rs` orders the copies, and `class.rs` the values. New case
  `objects/trait_order`. On Linux: fmt, clippy and `cargo doc` clean, 129 tests passed, 237 of
  237 cases passed with the debug and the release build, also with `--always-collect` and with
  Java 17, and `cargo conformance verify` found no stale record. The speed was not measured,
  because only the order of code changed. Passed on Linux and Windows in CI (`2b8eda6`).

- **2026-12-30** — Published `0.1.30` on GitHub and, from the same tag `v0.1.30`, on crates.io.
  The files of the draft were tried first: both programs passed 236 of 236 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 236 of 236 cases,
  and a small program that uses the library works. The website is set to offer `0.1.30` too.
  Only documentation changed.

- **2026-12-30** — Prepared version `0.1.30`: the version number, also of the ten parts, and the
  release notes, whose examples were tried with `0.1.29`, this version and Groovy. No code
  changed. On Linux: fmt, clippy and `cargo doc` clean, 129 tests passed, 236 of 236 cases passed
  with the debug and the release build, also with `--always-collect` and with Java 17, `cargo
  conformance verify` found no stale record, and `cargo publish --workspace --dry-run` built all
  eleven crates.

- **2026-12-30** — `map.f(1)` calls the closure that `withDefault` makes for the key `f`, which is
  also stored in the map, as in Groovy. This is so in closures whose delegate or owner is such a
  map, too. A closure in any map only counts as a method if it takes the arguments: otherwise
  `map.with { f(1) }` goes on to a function `f` of the script, and the exception names `f` and the
  class of the map instead of `doCall` and the closure. `closure_in_map` became `call_in_map`, and
  `try_code` is the part of `call_code` that runs a closure or finds that it does not fit. New case
  `objects/map_closures`. On Linux: fmt, clippy and `cargo doc` clean, 129 tests passed, 236 of
  236 cases passed with the debug and the release build, also with `--always-collect` and with
  Java 17, and `cargo conformance verify` found no stale record. Loops of calls of closures, also
  of those in maps, are as fast as in `0.1.29`. Passed on Linux and Windows in CI (`c6bbf88`).

- **2026-12-30** — Published `0.1.29` on GitHub and, from the same tag `v0.1.29`, on crates.io.
  The files of the draft were tried first: both programs passed 235 of 235 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 235 of 235 cases,
  and a small program that uses the library works. The website is set to offer `0.1.29` too.
  Only documentation changed.

- **2026-12-30** — Prepared version `0.1.29`: the version number, also of the ten parts, and the
  release notes, whose examples were tried with `0.1.28`, this version and Groovy. No code
  changed. On Linux: fmt, clippy and `cargo doc` clean, 129 tests passed, 235 of 235 cases passed
  with the debug and the release build, also with `--always-collect` and with Java 17, `cargo
  conformance verify` found no stale record, and `cargo publish --workspace --dry-run` built all
  eleven crates.

- **2026-12-30** — The code of a class uses declared methods before those that `metaClass` added to
  a subclass or to an object of one, as in Groovy: `f(1)`, `this.f(1)` and `other.f(1)`, also if
  the added one fits better, and setters in `x = 1` and `this.x = 1`. Added ones are used if no
  declared one fits, in closures (`f(1)` without `this`), for `*.f(1)`, for reading properties,
  and in the code of the subclass and of other classes. Before, the added one ran without an
  error. `call_direct` and the new `write_direct` ask `passes_over_added`; `call_private` became
  `call_own` and serves both. New case `objects/meta_class_subclass`. On Linux: fmt, clippy and
  `cargo doc` clean, 129 tests passed, 235 of 235 cases passed with the debug and the release
  build, also with `--always-collect` and with Java 17, and `cargo conformance verify` found no
  stale record. Loops of calls are as fast as in `0.1.28`; if a script uses `metaClass`, a loop
  that only makes such calls takes about 5 % longer. Passed on Linux and Windows in CI
  (`8eacce3`).

- **2026-12-29** — Published `0.1.28` on GitHub and, from the same tag `v0.1.28`, on crates.io.
  The files of the draft were tried first: both programs passed 234 of 234 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 234 of 234 cases,
  and a small program that uses the library works. The website is set to offer `0.1.28` too.
  Only documentation changed.

- **2026-12-29** — Prepared version `0.1.28`: the version number, also of the ten parts, and the
  release notes, whose examples were tried with `0.1.27`, this version and Groovy. No code
  changed. On Linux: fmt, clippy and `cargo doc` clean, 129 tests passed, 234 of 234 cases passed
  with the debug and the release build, also with `--always-collect` and with Java 17, `cargo
  conformance verify` found no stale record, and `cargo publish --workspace --dry-run` built all
  eleven crates.

- **2026-12-29** — Methods that `metaClass` adds no longer replace private ones of the class with
  the same parameters, as in Groovy. This is so for calls inside and outside the class, static
  methods, enums and single objects; an added `getP()` still reads the property `p`. Before, the
  added one ran without an error. `Meta` now keeps each closure once for every number of
  arguments that it accepts (`Variant`) and marks those that a private method hides, because
  `{ "x" }` can be hidden for `f()` but not for `f(1)`. So added closures also replace each other,
  and methods of the class, for single numbers of arguments; such calls were refused before.
  Traits use their own private methods too. New case `objects/meta_class_private`. On Linux: fmt,
  clippy and `cargo doc` clean, 129 tests passed, 234 of 234 cases passed with the debug and the
  release build, also with `--always-collect` and with Java 17, and `cargo conformance verify`
  found no stale record. Loops of method calls are as fast as in `0.1.27`.
  Passed on Linux and Windows in CI (`e3f6f2d`).

- **2026-12-29** — Published `0.1.27` on GitHub and, from the same tag `v0.1.27`, on crates.io.
  The files of the draft were tried first: both programs passed 233 of 233 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 233 of 233 cases,
  and a small program that uses the library works. The website is set to offer `0.1.27` too.
  Only documentation changed.

- **2026-12-29** — Prepared version `0.1.27`: the version number, also of the ten parts, and the
  release notes, whose examples were tried with `0.1.26`, this version and Groovy. No code
  changed. On Linux: fmt, clippy and `cargo doc` clean, 129 tests passed, 233 of 233 cases passed
  with the debug and the release build, also with `--always-collect` and with Java 17, `cargo
  conformance verify` found no stale record, and `cargo publish --workspace --dry-run` built all
  eleven crates.

- **2026-12-29** — The code of a class uses its own private methods before those of a subclass
  with the same name, if they accept the arguments: `f(1)`, `this.f(1)`, `other.f(1)`, `p` for a
  private `getP()`, operators and `this[1]`. Before, the public one of the subclass ran without
  an error. As in Groovy, `f(1)` and `p` in a closure and `*.f(1)` still find that of the subclass,
  and methods of categories compete with the private ones only. `call_direct` and `read_direct`
  are for calls and reads that the code itself makes; `call_value` and `read_property` stay for
  those of closures and the library. New case `objects/private_calls`. On Linux: fmt, clippy
  and `cargo doc` clean, 129 tests passed, 233 of 233 cases passed with the debug and the release
  build, also with `--always-collect` and with Java 17. The benchmarks are within 2 % of
  `aa76ec9`; library calls in the code of a class take about 4 % longer in a loop that does
  nothing else. Passed on Linux and Windows in CI (`320bc39`).

- **2026-12-29** — Private methods and closures in maps give way to categories, as in Groovy. A
  private method of a class or script loses to one of a category with the same parameters, and a
  closure in a map to every method of a category or of `metaClass` that accepts the arguments.
  Static methods that a class declares go first if they are called on the class or by name in its
  code, and so do private ones of a trait in the code of the trait. A class with a static method
  and a category with one of the same name, as in `A.f(1)`, were refused before. The syntax tree
  now notes private methods of scripts (`Function::is_private`), and `hir::Method` those from
  traits. New case `objects/category_private`; `0.1.26` gives another result in 15 of its 19
  lines. On Linux: fmt, clippy and `cargo doc` clean, 129 tests passed, 232 of 232 cases passed
  with the debug and the release build, also with `--always-collect` and with Java 17. The
  benchmarks are within 4 % of `0.1.26`, which is within the noise. Closures in maps and methods
  of maps take about 8 % longer in loops that do nothing else. In `call_value`, maps look for
  added methods in their own arm: other orders of the same steps slowed all calls of closures by
  about 10 %. Passed on Linux and Windows in CI (`aa76ec9`).

- **2026-12-29** — Published `0.1.26` on GitHub and, from the same tag `v0.1.26`, on crates.io.
  The files of the draft were tried first: both programs passed 231 of 231 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 231 of 231 cases,
  and a small program that uses the library works. The website is set to offer `0.1.26` too.
  Only documentation changed.

- **2026-12-29** — Prepared version `0.1.26`: the version number, also of the ten parts, and the
  release notes, whose examples were tried with `0.1.25`, this version and Groovy. No code
  changed. On Linux: fmt, clippy and `cargo doc` clean, 129 tests passed, 231 of 231 cases passed
  with the debug and the release build, also with `--always-collect` and with Java 17, `cargo
  conformance verify` found no stale record, and `cargo publish --workspace --dry-run` built all
  eleven crates.

- **2026-12-29** — Methods of the script compete with those of categories: with `def f(Object x)`
  in the script and `static f(Object self, String x)` in a category, `f('a')` calls the one of the
  category. As in Groovy, the one that fits best wins, and the one of the script if both have the
  same parameters. A method of a category also goes before a closure in a variable of the script.
  `print` and `println` in a closure call those of its owner, which can be of a category, and
  return `null`. Known cost: `f((Object) 'a')` is refused if a category has an `f` too, as for
  other casts that choose between methods. New case `objects/category_scripts`; `0.1.25` gives
  another result in 17 of its 27 lines. On Linux: fmt, clippy and `cargo doc` clean, 129 tests
  passed, 231 of 231 cases passed with the debug and the release build, also with
  `--always-collect` and with Java 17. The benchmarks are within 4 % of `0.1.25`, which is within
  the noise. In `use`, a call takes about 0.15 µs longer if a category has a method with the same
  name. The check for that is a function of its own (`is_in_category`), because it slowed
  the loop that runs the code by about 10 % inside it. Passed on Linux and Windows in CI (`7167b71`).

- **2026-12-28** — Published `0.1.25` on GitHub and, from the same tag `v0.1.25`, on crates.io.
  The files of the draft were tried first: both programs passed 230 of 230 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 230 of 230 cases,
  and a small program that uses the library works. The website is set to offer `0.1.25` too.
  Only documentation changed.

- **2026-12-28** — Prepared version `0.1.25`: the version number, also of the ten parts, and the
  release notes, whose examples were tried with `0.1.24`, this version and Groovy. No code
  changed. On Linux: fmt, clippy and `cargo doc` clean, 129 tests passed, 230 of 230 cases passed
  with the debug and the release build, also with `--always-collect` and with Java 17, `cargo
  conformance verify` found no stale record, and `cargo publish --workspace --dry-run` built all
  eleven crates.

- **2026-12-28** — Methods that a category has for closures are found: with
  `static twice(Closure self)`, `code.twice()` threw a missing method, or called a method of the
  script with this name. As in Groovy, a closure asks the categories before its owner and
  delegate, also for `f(1)` in its own code. There, a method for any object is left to the owner
  and delegate first (`call_category_in_closure` in `category.rs`), but not for `code.f(1)` and
  `"$name"(1)`. New case `objects/category_closures`; `0.1.24` gives another result in 28 of its
  33 lines. On Linux: fmt, clippy and `cargo doc` clean, 129 tests passed, 230 of 230 cases
  passed with the debug and the release build, also with `--always-collect` and with Java 17.
  `cargo speed` is not slower than `0.1.24`; in a closure in `use`, a call of a method of the
  script takes about 0.04 µs longer. Passed on Linux and Windows in CI (`cfe536c`).

- **2026-12-28** — Published `0.1.24` on GitHub and, from the same tag `v0.1.24`, on crates.io.
  The files of the draft were tried first: both programs passed 229 of 229 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 229 of 229 cases,
  and a small program that uses the library works. The website is set to offer `0.1.24` too.
  Only documentation changed.

- **2026-12-28** — Prepared version `0.1.24`: the version number, also of the ten parts, and the
  release notes, whose examples were tried with `0.1.23`, this version and Groovy. No code
  changed. On Linux: fmt, clippy and `cargo doc` clean, 129 tests passed, 229 of 229 cases passed
  with the debug and the release build, also with `--always-collect` and with Java 17, `cargo
  conformance verify` found no stale record, and `cargo publish --workspace --dry-run` built all
  eleven crates.

- **2026-12-28** — The items of a single list are the arguments of a method of a category if
  nothing takes the list, as in Groovy: `f([1, 2])` calls `static f(A self, int x, int y)`
  (`call_category_unpacked` in `category.rs`). For that, the choice had to follow Groovy too:
  the methods of all categories in use, of the class, of `metaClass` and of the library compete,
  and the closest to the arguments is called (`choose_category`). Of those with the same
  parameters, the one for the more special class wins, and then the one of the last category.
  Before, only the last category that had the name was asked, and it was used before most other
  methods: with `static take(String self, Object x)`, `'abc'.take(2)` called the category. Some
  calls that were refused work now. New cases `objects/category_lists` and
  `objects/category_overloads`; `0.1.23` gives another result in 26 of the 40 lines of the first
  and stops at the first call of the second. On Linux: fmt, clippy and `cargo doc` clean, 129
  tests passed, 229 of 229 cases passed with the debug and the release build, also with
  `--always-collect` and with Java 17. `cargo speed` is not slower than `0.1.23`; a call of a
  category method takes about 0.1 µs longer. Passed on Linux and Windows in CI (`cff2297`).

- **2026-12-28** — Added `.github/dependabot.yml`. Once a week, Dependabot opens one pull request
  for small updates of all crates, one for each larger one, and one for all actions, which
  stay pinned to commits. An update that brings a new package into the program also needs a
  line in `THIRD-PARTY-LICENSES.md`, which Dependabot does not write. The file was compared with
  the published schema. The first run (`61b95fd`) found every crate and action up to date.
  Dependabot alerts and pull requests for security fixes are on in the settings of the
  repository, with no alert open. No code changed.

- **2026-12-28** — Published `0.1.23` on GitHub and, from the same tag `v0.1.23`, on crates.io.
  The files of the draft were tried first: both programs passed 227 of 227 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 227 of 227 cases,
  and a small program that uses the library works. The website is set to offer `0.1.23` too.
  Only documentation changed.

- **2026-12-28** — Prepared version `0.1.23`: the version number, also of the ten parts, and the
  release notes, whose examples were tried with `0.1.22`, this version and Groovy. No code
  changed. On Linux: fmt, clippy and `cargo doc` clean, 129 tests passed, 227 of 227 cases passed
  with the debug and the release build, also with `--always-collect` and with Java 17, `cargo
  conformance verify` found no stale record, and `cargo publish --workspace --dry-run` built all
  eleven crates.

- **2026-12-28** — A method that `metaClass` added competes with those that the class declares and
  those of Groovy and Java, and the one that fits the arguments best is called, as in Groovy
  (`choose_added` in `meta.rs`). Before, an added one was always used if it accepted the
  arguments: after adding `f(Object)`, `f(1)` ignored a declared `f(int)`, and after
  `String.metaClass.take = { Object x -> }`, `'abc'.take(2)` did not call Groovy's. Added
  setters still come first when a property is set, because Groovy does that too. Where the
  parameter types of a method of a library are not known here, the call is refused unless the
  added one names the classes of the arguments. `println` of an own class with a declared
  `println(Object)` works now, because no `PrintWriter` exists here. New case
  `objects/meta_class_overloads`; `0.1.22` gave wrong results in 27 of its lines. On Linux:
  fmt, clippy and `cargo doc` clean, 129 tests passed, 227 of 227 cases passed with the debug and
  the release build, also with `--always-collect` and with Java 17, and `cargo conformance
  verify` found no stale record. Calls of added methods without a rival are not slower than in
  `0.1.22`; with one, a call takes about 0.3 µs longer. Passed on Linux and Windows in
  CI (`edb2421`).

- **2026-12-28** — If nothing takes a single list, its items are the arguments of a method that
  `metaClass` added, as in Groovy (`call_added_unpacked` in `meta.rs`): `f([1, 2])` calls an
  added `f(int, int)`. Before, it threw a missing method, or called a declared method that fits
  worse. Added and declared methods compete for the items, and an added one converts them,
  unlike a declared one. A method that was added to a superclass or interface is refused there,
  because Groovy only calls it if it did not use the class before. New case
  `objects/meta_class_lists`. On Linux: fmt, clippy and `cargo doc` clean, 129 tests passed, 226
  of 226 cases passed with the debug and the release build, also with `--always-collect` and
  with Java 17, and `cargo conformance verify` found no stale record. Calls are not slower than
  in `0.1.22`, except those of library methods with a single list after a script changed a
  `metaClass`, which take about 0.05 µs longer. Passed on Linux and Windows in CI (`5317610`).

- **2026-12-28** — Published `0.1.22` on GitHub and, from the same tag `v0.1.22`, on crates.io.
  The files of the draft were tried first: both programs passed 225 of 225 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 225 of 225 cases,
  and a small program that uses the library works. The website is set to offer `0.1.22` too.
  Only documentation changed.

- **2026-12-28** — Prepared version `0.1.22`: the version number, also of the ten parts, and the
  release notes, which say that nothing changes for users. The help texts and a script with
  many features give the same output as `0.1.21`. No code changed. On Linux: fmt, clippy and
  `cargo doc` clean, 129 tests passed, 225 of 225 cases passed with the debug and the release
  build, also with `--always-collect` and with Java 17, `cargo conformance verify` found no
  stale record, and `cargo publish --workspace --dry-run` built all eleven crates.

- **2026-12-28** — Simplified code without changing behavior. 93 places that matched on
  `true` and `false` use `if` and `else` now, and 30 paths that an import makes needless are
  short. Repeated code has one place: `enclosing_classes` and `could_take` in `sema`,
  `added_methods` in `runtime/src/methods.rs`, `regex_of` in `stdlib/src/pattern.rs`. Removed
  were three wrappers around one call (`equal_lists`, `call_with` and `set` of the regex
  parser) and 12 comments that repeated a name. `Cursor::accept_changes` stays although
  nothing calls it, because it is public in `rustgroovy-runtime`. The library API of the
  crate `rustgroovy` is the same. Checked on Linux: 225 of 225
  cases in debug and release, both also with `--always-collect`, and with Java 17; 129 tests;
  fmt, clippy and `cargo doc` clean; verify 0 stale; `cargo speed` differs by at most 2 % from
  the build before. Passed on Linux and Windows in CI (`fdbd4f2`).

- **2026-12-28** — Removed 249 more documentation comments that repeated a name or signature.
  Two of them were wrong: `Array` also holds primitive items, not only objects. An audit for
  such comments also found old statements, which are corrected: `docs/roadmap.md` said that
  classes, exceptions and JSON do not exist here, `docs/architecture.md` had a column about
  phases, and this file named 207 cases and `publish = false` for all crates. In `map.rs`, a
  pattern for `subMap` that could never match is gone. Behavior did not change. Checked on
  Linux: 225 of 225 cases in debug and release, both also with `--always-collect`, and with
  Java 17; 129 tests; fmt, clippy and `cargo doc` clean; verify 0 stale. Still open: the loop
  of 100 million rounds in the table of `README.md` takes 2.51 s there, but a similar one took
  about 1.55 s now.

- **2026-12-28** — Removed 104 documentation comments that only repeated the name below them,
  such as "The condition." on `condition`, most of them in `ast`, `runtime` and `sema`. The lint
  `missing_docs` asked for them, so it moved from the workspace to `crates/cli`, and the
  attributes that allowed exceptions from it are gone. Comments that show Groovy syntax or give
  a reason stayed. No code changed: without comments and these attributes, all files are the
  same as before. Checked on Linux: 225 of 225 cases in debug and release, both also with
  `--always-collect`, and with Java 17; 129 tests; fmt, clippy and `cargo doc` clean; verify
  0 stale.

- **2026-12-28** — Published `0.1.21` on GitHub and, from the same tag `v0.1.21`, on crates.io.
  The files of the draft were tried first: both programs passed 225 of 225 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 225 of 225 cases,
  and a small program that uses the library works. The website offers `0.1.21` too. Only
  documentation changed.

- **2026-12-28** — Prepared version `0.1.21`: the version number, also of the ten parts, and the
  release notes, whose examples were tried with `0.1.20`, this version and Groovy. No code
  changed. On Linux: fmt and clippy clean, 129 tests passed, 225 of 225 cases passed with the
  debug and the release build, also with `--always-collect` and with Java 17, `cargo conformance
  verify` found no stale record, and `cargo publish --workspace --dry-run` built all eleven
  crates.

- **2026-12-28** — An object that gets a member through its own `metaClass` copies what was added to
  its class until then (`Added::for_object` in `meta.rs`), as in Groovy. Before, objects older
  than those additions threw a missing method, and for newer ones the call was refused. In the
  copy static additions act like any others, except that a static `isName` reads no property.
  Later additions to the class do not reach the object, those to superclasses do. New case
  `objects/meta_class_of_objects`. On Linux: fmt and clippy clean, 129 tests passed, 225 of 225
  cases passed with the debug and the release build, also with `--always-collect` and with Java
  17, and `cargo conformance verify` found no stale record. Two loops of calls were not slower
  than in `0.1.20`. Passed on Linux and Windows in CI (`d2028f4`).

- **2026-12-27** — Published `0.1.20` on GitHub and, from the same tag `v0.1.20`, on crates.io.
  The files of the draft were tried first: both programs passed 224 of 224 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 224 of 224 cases,
  and a small program that uses the library works. The website offers `0.1.20` too. Only
  documentation changed.

- **2026-12-27** — Prepared version `0.1.20`: the version number, also of the ten parts, and the
  release notes, whose examples were tried with `0.1.19`, this version and Groovy. No code
  changed. On Linux: fmt and clippy clean, 129 tests passed, 224 of 224 cases passed with the
  debug and the release build, also with `--always-collect` and with Java 17, `cargo conformance
  verify` found no stale record, and `cargo publish --workspace --dry-run` built all eleven
  crates.

- **2026-12-27** — Methods `isName` of categories read properties if they return a `boolean`, and
  a getter for `String` also reads a property of a `GString`. Before, both threw a missing
  property. As in Groovy, one method name reads each property (`category_getters` in
  `category.rs`): the last `use` decides it, `isName` goes before `getName`, and it stays after
  an inner `use` ends. So some scripts that found `getName` before now get `isName` or a missing
  property, like in Groovy. A `GString` is only converted for `object.name`; with `with`, `*.`
  or a computed name Groovy throws `argument type mismatch`, and so does this. Reading such a
  property of null throws a `NullPointerException` now and is not refused. New case
  `objects/category_properties`. On Linux: fmt and clippy clean, 129 tests passed, 224 of 224
  cases passed with the debug and the release build, also with `--always-collect` and with Java
  17, and `cargo conformance verify` found no stale record. Four loops were not slower than in
  `0.1.19`. Passed on Linux and Windows in CI (`4d9d17d`).

- **2026-12-27** — Published `0.1.19` on GitHub and, from the same tag `v0.1.19`, on crates.io.
  The files of the draft were tried first: both programs passed 223 of 223 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 223 of 223 cases,
  and a small program that uses the library works. The website offers `0.1.19` too. Only
  documentation changed.

- **2026-12-27** — Prepared version `0.1.19`: the version number, also of the ten parts, and the
  release notes, whose examples were tried with `0.1.18`, this version and Groovy. No code
  changed. On Linux: fmt and clippy clean, 129 tests passed, 223 of 223 cases passed with the
  debug and the release build, also with `--always-collect` and with Java 17, `cargo conformance
  verify` found no stale record, and `cargo publish --workspace --dry-run` built all eleven
  crates.

- **2026-12-27** — A `GString` finds the methods that `metaClass` or a category in use adds to
  `String`; before, the call threw a missing method. As in Groovy, its own methods and what was
  added to `GString`, `CharSequence` or `Object` go first, and added properties are not found.
  `call_library_added` makes the text only if `String` has an added method of that name, so that
  closures in the `GString` do not run needlessly. New case `objects/gstring_additions`. On
  Linux: fmt and clippy clean, 129 tests passed, 223 of 223 cases passed with the debug and the
  release build, also with `--always-collect` and with Java 17, and `cargo conformance verify`
  found no stale record. Three loops were not slower than in `0.1.18`. Passed on Linux and
  Windows in CI (`14fb114`).

- **2026-12-27** — Published `0.1.18` on GitHub and, from the same tag `v0.1.18`, on crates.io.
  The files of the draft were tried first: both programs passed 222 of 222 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 222 of 222 cases,
  and a small program that uses the library works. The website offers `0.1.18` too. Only
  documentation changed.

- **2026-12-27** — Prepared version `0.1.18`: the version number, also of the ten parts, and the
  release notes. The speed was measured again for the notes, with the same result. No code
  changed. On Linux: fmt and clippy clean, 129 tests passed, 222 of 222 cases passed with the
  debug and the release build, also with `--always-collect` and with Java 17, `cargo conformance
  verify` found no stale record, and `cargo publish --workspace --dry-run` built all eleven
  crates.

- **2026-12-27** — Method calls and properties after a script changed a `metaClass` are as fast
  as in `0.1.16` again. In `0.1.17`, `call_added`, `read_added` and `write_added` looked for own
  members on every use; now they only do so if something with that name was added above the
  class. Median of 11 runs: 0.157 s in `0.1.16`, 0.189 s in `0.1.17`, 0.154 s now; with
  additions to a superclass 0.403 s, 0.482 s and 0.403 s. Results do not change, so there is no
  new case. On Linux: fmt and clippy clean, 129 tests passed, 222 of 222 cases passed with the
  debug and the release build, also with `--always-collect` and with Java 17, and `cargo
  conformance verify` found no stale record. Passed on Linux and Windows in CI (`4d340a9`).

- **2026-12-27** — Published `0.1.17` on GitHub and, from the same tag `v0.1.17`, on crates.io.
  The files of the draft were tried first: both programs passed 222 of 222 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 222 of 222 cases,
  and a small program that uses the library works. The website offers `0.1.17` too. Only
  documentation changed.

- **2026-12-27** — Prepared version `0.1.17`: the version number, also of the ten parts, and the
  release notes. A script for the notes was compared with `0.1.16` and with Groovy. No code
  changed. On Linux: fmt and clippy clean, 129 tests passed, 222 of 222 cases passed with the
  debug and the release build, also with `--always-collect` and with Java 17, `cargo conformance
  verify` found no stale record, and `cargo publish --workspace --dry-run` built all eleven
  crates. A loop of method calls is as fast as in `0.1.16`; after a script changed a
  `metaClass`, it took 0.195 s instead of 0.158 s, probably because `call_added` now always looks for
  own methods.

- **2026-12-27** — Objects find the methods that `metaClass.static` adds, as in Groovy: `Added`
  in `crates/interp/src/meta.rs` keeps those of both kinds together, and of two with the same
  parameters the one added last counts. Before, `new Name().f()` threw a
  `MissingMethodException`. As properties, static accessors only work for objects of
  subclasses. Members of a subclass come before static ones added above it. Case:
  `objects/meta_class_static_on_objects`. On Linux: fmt and clippy clean, 129 tests passed,
  222 of 222 cases passed with the debug and the release build, also with `--always-collect`
  and with Java 17, and `cargo conformance verify` found no stale record. Passed on Linux and
  Windows in CI (`67eafb5`).

- **2026-12-26** — Published `0.1.16` on GitHub and, from the same tag `v0.1.16`, on crates.io.
  The files of the draft were tried first: both programs passed 221 of 221 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 221 of 221 cases,
  and a small program that uses the library works. The website offers `0.1.16` too. Only
  documentation changed.

- **2026-12-26** — Promo videos in `video/`, which is not tracked: `rustgroovy-tanitim-tr.mp4`
  and `rustgroovy-tanitim-en.mp4`, 68 seconds each, with music and without a voice.
  `video/kaynak/make.sh` builds both from HTML and computed sound; `video/kaynak/README.md` says
  where each number comes from. They were measured again: `println` takes 0.002 s against 0.78 s,
  and a loop of 100 million rounds 1.58 s against 0.86 s, so they differ from the table in
  `README.md`. The code shown was run with rustgroovy and Groovy, with the same results. The
  sound was checked only by measuring it. No code of the project changed; `cargo conformance
  check` passed 221 of 221 cases.

- **2026-12-26** — Website, in its own repository in `web/`: it can now be found better by search
  engines and AI search. Added canonical links, preview data for shared links, structured data
  (schema.org), `robots.txt`, `sitemap.xml`, `rss.xml`, `llms.txt`, `llms-full.txt` and a docs
  page with questions and answers. All are generated from the pages without new dependencies.
  The site is hosted at `https://rustgroovy.vercel.app`; `site` in `web/astro.config.ts` has to
  change with the domain. `public/googleeb98f86e835ae916.html` proves the ownership to Google
  Search Console, and `public/BingSiteAuth.xml` to Bing Webmaster Tools; both must stay. The
  sitemap was sent to both. The README links to the site. `npm run build` reports no errors and
  no internal link is broken.

- **2026-12-26** — Prepared version `0.1.16`: the version number, also of the ten parts, and the
  release notes. Scripts for the notes were compared with `0.1.15` and with Groovy. No code
  changed. On Linux: fmt and clippy clean, 129 tests passed, 221 of 221 cases passed with the
  debug and the release build, also with `--always-collect` and with Java 17, `cargo conformance
  verify` found no stale record, and `cargo publish --workspace --dry-run` built all eleven
  crates.

- **2026-12-26** — Classes of the script have the properties `canonicalName`, `typeName`,
  `packageName`, `enum`, `interface`, `primitive`, `array`, `componentType`, `superclass` and
  `interfaces`, and their getters. Before, most of them threw a `MissingPropertyException`,
  although Groovy has them. The other properties of `java.lang.Class` are refused now. Library
  classes have the same ones except the last two; the answers for 133 of them were compared
  with Groovy. The class of an enum constant with a body has its number as `simpleName`, not
  an empty text. Case: `objects/class_properties`. On Linux: fmt and clippy clean, 129 tests
  passed, 221 of 221 cases passed with the debug and the release build, also with
  `--always-collect` and with Java 17, and `cargo conformance verify` found no stale record.
  Passed on Linux and Windows in CI (`ded7d8c`).

- **2026-12-26** — Published `0.1.15` on GitHub and, from the same tag `v0.1.15`, on crates.io.
  The files of the draft were tried first: both programs passed 220 of 220 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 220 of 220 cases,
  and a small program that uses the library works. The website offers `0.1.15` too. Only
  documentation changed.

- **2026-12-26** — Prepared version `0.1.15`: the version number, also of the ten parts, and the
  release notes. A script for the notes was compared with `0.1.14` and with Groovy. No code
  changed. On Linux: fmt and clippy clean, 129 tests passed, 220 of 220 cases passed with the
  debug and the release build, also with `--always-collect` and with Java 17, `cargo conformance
  verify` found no stale record, and `cargo publish --workspace --dry-run` built all eleven
  crates.

- **2026-12-26** — Static initializers of a class of the script now run only when a static field
  or method is used or an object is made. Before, `Name.simpleName`, a missing property or
  method, `use(Name)`, and a static member of a superclass ran those of `Name` too. Case:
  `objects/static_initializers`. On Linux: fmt and clippy clean, 129 tests passed, 220 of 220
  cases passed with the debug and the release build, also with `--always-collect`, and `cargo
  conformance verify` found no stale record. A loop of static calls takes as long as before.
  Passed on Linux and Windows in CI (`1ca1359`).

- **2026-12-26** — Published `0.1.14` on GitHub and, from the same tag `v0.1.14`, on crates.io.
  The files of the draft were tried first: both programs passed 219 of 219 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 219 of 219 cases,
  and a small program that uses the library works. The website offers `0.1.14` too. Only
  documentation changed.

- **2026-12-26** — Prepared version `0.1.14`: the version number, also of the ten parts, and the
  release notes. A script for the notes was compared with `0.1.13` and with Groovy. No code
  changed. On Linux: fmt and clippy clean, 129 tests passed, 219 of 219 cases passed with the
  debug and the release build, also with `--always-collect` and with Java 17, `cargo conformance
  verify` found no stale record, and `cargo publish --workspace --dry-run` built all eleven
  crates.

- **2026-12-26** — Constants of an enum, and other objects that static initializers make, now see
  what `metaClass` adds if adding it is what runs these initializers. `add_to_meta_class` takes
  the list of older objects (`Meta::older`) before it initializes the class, and only once.
  Objects that existed before still do not see it, as in Groovy. Case:
  `objects/meta_class_static_objects`. On Linux: fmt and clippy clean, 129 tests passed, 219 of
  219 cases passed with the debug and the release build, also with `--always-collect`, and
  `cargo conformance verify` found no stale record. Passed on Linux and Windows in CI
  (`ea2d43e`).

- **2026-12-26** — Published `0.1.13` on GitHub and, from the same tag `v0.1.13`, on crates.io.
  The files of the draft were tried first: both programs passed 218 of 218 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 218 of 218 cases,
  and a small program that uses the library works. The website offers `0.1.13` too. Only
  documentation changed.

- **2026-12-26** — Prepared version `0.1.13`: the version number, also of the ten parts, and the
  release notes. Scripts for the notes were compared with `0.1.12` and with Groovy. No code
  changed. On Linux: fmt and clippy clean, 129 tests passed, 218 of 218 cases passed with the
  debug and the release build, also with `--always-collect` and with Java 17, `cargo conformance
  verify` found no stale record, and `cargo publish --workspace --dry-run` built all eleven
  crates.

- **2026-12-26** — Properties that `metaClass` adds: after `Name.metaClass.getAbc = { ... }`,
  `object.Abc` finds the property, and setting it throws a `ReadOnlyPropertyException`, also for
  `metaClass.static` and for values of the library such as strings and maps. Three things that
  belong to it changed too: `object.Abc = x` no longer calls an added `setAbc`; an assignment in
  a closure such as `object.with { x = 1 }` tries the next object if `x` of the first cannot be
  set; and the same holds for inner classes. Reading `Abc` of an object whose class has or
  inherits `getAbc`, while `metaClass` added one to a superclass, is now refused, as for `abc`.
  Case: `objects/meta_class_added_properties`. On Linux: fmt and clippy clean, 129 tests passed,
  218 of 218 cases passed with the debug and the release build, also with `--always-collect`,
  and `cargo conformance verify` found no stale record. Passed on Linux and Windows in CI
  (`afa5d52`).

- **2026-12-26** — Added `.github/FUNDING.yml` for GitHub Sponsors and Patreon. The
  account `emirfaruktopal` had no Sponsors profile that day; the owner has to create it before
  that link can take sponsors. No code changed and no checks were run.

- **2026-12-25** — Published `0.1.12` on GitHub and, from the same tag `v0.1.12`, on crates.io.
  The files of the draft were tried first: both programs passed 217 of 217 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 217 of 217 cases,
  and a small program that uses the library works. The page on docs.rs was not built yet. After
  a release, `version` in `web/src/data/site.ts` changes too. Only documentation changed.

- **2026-12-25** — Prepared version `0.1.12`: the version number, also of the ten parts, and the
  release notes. Scripts for the notes were compared with `0.1.11` and with Groovy. No code
  changed. On Linux: fmt and clippy clean, 129 tests passed, 217 of 217 cases passed with the
  debug and the release build, also with `--always-collect` and with Java 17, `cargo conformance
  verify` found no stale record, and `cargo publish --workspace --dry-run` built all eleven
  crates.

- **2026-12-25** — Objects of script classes, enums, the script itself, `GString` and
  `JsonBuilder` are a `GroovyObject`, as in Groovy; before, only closures were. Records, and
  the classes of Java, are not. `Class::groovy_object` also says how many steps away it is, so
  that the same method is chosen. Three distances were wrong and are corrected with numbers
  from Groovy's `MetaClassHelper`: each superclass on the way to an interface is a step,
  `Comparable` belongs to `Enum` and not to each enum, and the class of a script is one below
  `Script`. Of 221 calls with overloads, all chose the same method as Groovy, except for 14
  that are ambiguous there and refused here. The new case `objects/groovy_object` was recorded
  with Groovy. On Linux: fmt and clippy clean, 129 tests passed, 217 of 217 cases passed with
  the debug and the release build, also with `--always-collect`.

- **2026-12-25** — With `--classpath`, types that only Java has are recognised above classes that
  exist here: `treeMap instanceof SortedMap` and `list instanceof RandomAccess` are true. The
  same holds for `in`, `switch`, `isInstance`, `grep`, casts, typed variables, parameters,
  arrays and categories. Before, checks answered `false` and calls could reach the wrong
  method without saying so. `Host::is_subclass` asks the JVM once for each pair of classes;
  `Class::extends` alone only knows the classes here. How close a class is to such a type is
  not known, so a choice between several methods with as many parameters is refused, as is
  collecting arguments in an array of such a type. The new case `jvm/type_checks` was recorded
  with Groovy. On Linux: fmt and clippy clean, 129 tests passed, 216 of 216 cases passed with
  the debug and the release build, also with `--always-collect` and with Java 17, and `verify`
  found nothing stale. A loop of nothing but type checks takes about 7% longer. Several runs
  of the cases at the same time disturb each other, because `scripts/organize_files` uses a
  fixed directory.

- **2026-12-25** — A website in `web/`: Home, Blog with three posts, Docs with seven pages, and
  a link to GitHub. `web/` is a Git repository of its own, pushed to
  `emirfaruktopal/rustgroovyweb` (private), and must not be added to this one. The site is not
  hosted anywhere yet. It is a static site made with Astro and TypeScript, has its own
  dependencies, and does not touch the Rust workspace. A home page that was already there was
  kept and split into shared parts. It imports nothing from outside `web/`. The Groovy examples
  of the blog and the docs show the output of `0.1.11`; it equals the output of Groovy except
  for the two that show a refusal. The Rust examples were compiled and run. `npm run build`
  reports no errors, no link is broken, and no page is wider than a screen of 320 pixels. Tried
  only in the browser of the Claude app.

- **2026-12-25** — Badges at the top of the README. The one for CI shows only the Linux job,
  because the whole workflow counts as failed while GitHub has no macOS runner. "Open in
  GitHub Codespaces" replaced a badge for Gitpod, because its successor Ona accepts no new
  users; that a codespace starts was not tried. All images load. Only documentation changed.

- **2026-12-25** — Published `0.1.11` on GitHub and, from the same tag `v0.1.11`, on crates.io.
  The files of the draft were tried first: both programs passed 215 of 215 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 215 of 215 cases, a
  small program that uses the library works, and docs.rs shows the new version. Only
  documentation changed.

- **2026-12-25** — Prepared version `0.1.11`: the version number, also of the ten parts, and the
  release notes. A script for the notes was compared with `0.1.10` and with Groovy. No code
  changed. On Linux: fmt and clippy clean, 129 tests passed, 215 of 215 cases passed with the
  debug and the release build, also with `--always-collect`, `cargo conformance verify` found
  no stale record, and `cargo publish --workspace --dry-run` built all eleven crates.

- **2026-12-25** — Collections: methods of iterators and the classes of parts of maps now match
  Groovy. `State::Derived` in `runtime/src/cursor.rs` is an iterator that reads another one as
  lazily as Groovy does, and `stdlib/src/iterator.rs` has the methods that return one. Methods
  of objects such as `any` were reported as missing for iterators, because `accepts_call` did
  not look at them. `class_in` in `runtime/src/value.rs` chooses the class of a view or entry
  by its map. Parts of sorted keys are the new `Class::TreeSet` (see the technical decisions).
  The first version made that name known to scripts, and `jvm/other_collections` found that
  `new TreeSet(...)` then failed with `--classpath`. `Bridge.java` can now copy a `TreeSet` and
  was compiled with Java 17, whose bytes for the old source were the same as before. New cases:
  `collections/iterator_methods`, `collections/sorted_keys` and `jvm/sorted_sets`. On Linux:
  fmt and clippy clean, 129 tests passed, 215 of 215 cases passed with the debug and the
  release build, also with `--always-collect`, and `cargo conformance verify` found no stale
  record. Compared with `0.1.10`, no benchmark in `crates/cli/benches/speed` got slower by more
  than 3 %, which is within the noise. Passed on Linux and Windows in CI (`d825876`).

- **2026-12-25** — Published `0.1.10` on GitHub and, from the same tag `v0.1.10`, on crates.io.
  The files of the draft were tried first: both programs passed 212 of 212 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 212 of 212 cases, a
  small program that uses the library works, and docs.rs shows the new version. Only
  documentation changed.

- **2026-12-25** — Prepared version `0.1.10`: the version number, also of the ten parts, and the
  release notes. Scripts for the notes were compared with `0.1.9` and with Groovy. No code
  changed. On Linux: fmt and clippy clean, 129 tests passed, 212 of 212 cases passed with the
  debug and the release build, also with `--always-collect`, `cargo conformance verify` found
  no stale record, and `cargo publish --workspace --dry-run` built all eleven crates.

- **2026-12-25** — A static method may now hide any inherited method, except in the two cases
  that `docs/compatibility.md` lists as refused (`check_methods` in `sema/src/class.rs`).
  Before, one with another return type, over a final method or over a method of objects was an
  error. Comparing this with Groovy showed that `f()` without a receiver was wrong when a
  subclass hides `f`: Groovy chooses the method when it compiles the call. The resolver does the
  same now (`hidden_static`), but only if a subclass has a method with that name, so other calls
  keep their fast path. New case: `objects/static_hiding`. On Linux: fmt and clippy clean, 129
  tests passed, 212 of 212 cases passed with the debug and the release build, also with
  `--always-collect`, and `cargo conformance verify` found no stale record. The speed was not
  measured, because the interpreter did not change. Passed on Linux and Windows in CI
  (`37f05ec`).

- **2026-12-25** — Published `0.1.9` on GitHub and, from the same tag `v0.1.9`, on crates.io.
  The files of the draft were tried first: both programs passed 211 of 211 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 211 of 211 cases, a
  small program that uses the library works, and docs.rs shows the new version. Only
  documentation changed.

- **2026-12-25** — Prepared version `0.1.9`: the version number, also of the ten parts, and the
  release notes. Scripts for the notes were compared with `0.1.8` and with Groovy. No code
  changed. On Linux: fmt and clippy clean, 129 tests passed, 211 of 211 cases passed with the
  debug and the release build, also with `--always-collect`, `cargo conformance verify` found
  no stale record, and `cargo publish --workspace --dry-run` built all eleven crates.

- **2026-12-25** — `Name.x = value` now calls a setter that `metaClass.static` added
  (`write_added_static` in `meta.rs`), before categories and the members of the class. Before,
  a static field `x` was set without a message. As in Groovy, the setter that was added last is
  used, and the value is converted to its parameter. One added to a superclass or interface is
  refused like the getters, unless the class has the field or setter itself. New case:
  `objects/meta_class_static_setters`. On Linux: fmt and clippy clean, 129 tests passed, 211 of
  211 cases passed with the debug and the release build, also with `--always-collect`, and
  `cargo conformance verify` found no stale record. The scripts of `cargo speed` were within
  4 % of `0.1.8`. Passed on Linux and Windows in CI (`b817a6f`).

- **2026-12-25** — Published `0.1.8` on GitHub and, from the same tag `v0.1.8`, on crates.io.
  The files of the draft were tried first: both programs passed 210 of 210 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 210 of 210 cases, a
  small program that uses the library works, and docs.rs shows the new version. Only
  documentation changed.

- **2026-12-25** — Prepared version `0.1.8`: the version number, also of the ten parts, and the
  release notes. Scripts for the notes were compared with `0.1.7` and with Groovy. No code
  changed. On Linux: fmt and clippy clean, 129 tests passed, 210 of 210 cases passed with the
  debug and the release build, also with `--always-collect`, `cargo conformance verify` found
  no stale record, and `cargo publish --workspace --dry-run` built all eleven crates.

- **2026-12-25** — `Name.x` now calls a getter that `metaClass.static` added
  (`read_added_static` in `meta.rs`), before categories and the members of the class. One added
  to a superclass or interface is refused: Groovy finds it only if the class was not used
  before. Two related defects had to be corrected with it. In the code of a class, `Name.x` is
  now its static field, as `this.x` already was (`this_field` in `expression.rs`); before, a
  `static getX()` or `setX()` of the class was called. Changing a metaclass now initializes the
  class. New case: `objects/meta_class_static_getters`. On Linux: fmt and clippy clean, 129
  tests passed, 210 of 210 cases passed with the debug and the release build, also with
  `--always-collect`, and `cargo conformance verify` found no stale record. The scripts of
  `cargo speed` were within 3 % of `0.1.7`. Passed on Linux and Windows in CI (`bfb63a0`).

- **2026-12-25** — Published `0.1.7` on GitHub and, from the same tag `v0.1.7`, on crates.io.
  The files of the draft were tried first: both programs passed 209 of 209 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 209 of 209 cases,
  and a small program that uses the library works. Only documentation changed.

- **2026-12-25** — Prepared version `0.1.7`: the version number, also of the ten parts, and the
  release notes. A script for the notes was compared with `0.1.6` and with Groovy. No code
  changed. On Linux: fmt and clippy clean, 129 tests passed, 209 of 209 cases passed with the
  debug and the release build, also with `--always-collect`, `cargo conformance verify` found
  no stale record, and `cargo publish --workspace --dry-run` built all eleven crates.

- **2026-12-25** — `object.x` now calls an `isX` that `metaClass` added. Groovy reads what was
  added last of `getX`, `isX` and a value for `x`, so `Added` keeps the last getter of each
  property (`getters` in `meta.rs`). This also corrected `getX`, which always won over a value,
  and closures such as `{ a -> }`, which are not getters. New case:
  `objects/meta_class_getters`. On Linux: fmt and clippy clean, 129 tests passed, 209 of 209
  cases passed with the debug and the release build, also with `--always-collect`, and
  `cargo conformance verify` found no stale record. Passed on Linux and
  Windows in CI (`fc80dc8`).

- **2026-12-25** — Published `0.1.6` on GitHub and, from the same tag `v0.1.6`, on crates.io.
  The files of the draft were tried first: both programs passed 208 of 208 cases, the one for
  Windows only in the workflow. The program installed from crates.io passed 208 of 208 cases, a
  small program that uses the library works, and docs.rs shows the new version. Only
  documentation changed.

- **2026-12-25** — Prepared version `0.1.6`: the version number, also of the ten parts, and the
  release notes. A script for the notes was compared with `0.1.5` and with Groovy. No code
  changed. On Linux: fmt and clippy clean, 129 tests passed, 208 of 208 cases passed with the
  debug and the release build, also with `--always-collect`, `cargo conformance verify` found
  no stale record, and `cargo publish --workspace --dry-run` built all eleven crates.

- **2026-12-25** — Corrected properties next to an `isX()` of the class. `boolean x` gets
  `getX()` and `isX()` unless the class has a `getX()` or an `isX()` that returns `boolean`
  (`add_accessors`), so a class can now have two methods `isX()`. As in Groovy, calls prefer
  the one of the property (`find_methods`), and `super.isX()` the declared one
  (`declared_instead`). Reading `object.x` prefers `boolean isX()` to `getX()` (`getter`),
  which was wrong in more cases than known, for example with an inherited `isX()`. That a
  getter has no `isX()` is now remembered; without that, reads of `object."$name"` were
  38 % slower. They are now about 5 % slower than in `0.1.5`, and the scripts of `cargo speed`
  are within 6 %. New case: `core/boolean_properties`. On Linux: fmt and clippy clean, 129
  tests passed, 208 of 208 cases passed with the debug and the release build, also with
  `--always-collect`, and `cargo conformance verify` found no stale record. Passed on Linux and
  Windows in CI (`91a879f`).

- **2026-12-25** — Published `0.1.5` on crates.io from the tag `v0.1.5`, after the release on
  GitHub on 2026-12-24. The files of the draft were tried first: both programs passed 207 of 207
  cases, the one for Windows only in the workflow. All eleven crates went up in one run of
  `cargo publish --workspace`, because the limit for new crates no longer applies. The
  program installed from crates.io passed 207 of 207 cases, a small program that uses the
  library works, and docs.rs has a page for `rustgroovy`. Only documentation changed.

- **2026-12-24** — Prepared version `0.1.5`: the version number, also of the ten parts, and the
  release notes. Corrected a new test and the examples of the library, which failed on Windows
  in CI: `println` ends lines with `\r\n` there, as in Java, but they expected `\n`. The
  documentation of `run` now says so. No code changed. On Linux: fmt and clippy clean, 129
  tests passed, 207 of 207 cases passed with the debug and the release build, also with
  `--always-collect`, `cargo conformance verify` found no stale record, and `cargo publish
  --workspace --dry-run` built all eleven crates. Passed on Linux and Windows in CI (`b0716a5`).

- **2026-12-24** — Made the crate `rustgroovy` a library too, so that docs.rs has a page for it
  and Rust programs can run scripts, as the maintainer asked. Public are `run`, `Script`
  (`name`, `args`, `check`, `run`), `Error` and `ErrorKind`. They have types of their own,
  because the other crates have no stable interface; changing them breaks other people's code.
  Each run gets a thread with the stack that scripts need. `--classpath` is not offered,
  because Java classes print to the standard output of the process. The command line moved
  from `main.rs` to `command.rs` and runs scripts through the same function `execute`. It
  works as before. New tests: `crates/cli/tests/library.rs` and three examples in the
  documentation. Needs a new version to reach docs.rs. On Linux: fmt and clippy clean, 129
  tests passed, 207 of 207 cases passed with the debug and the release build, also with
  `--always-collect`. `cargo speed` is within 5 % of `0.1.4`. Failed on Windows in CI
  (`ba3cbd6`), see above.

- **2026-12-24** — Added the workflow `codspeed.yml` for CodSpeed, as the maintainer asked.
  It runs the eight scripts of `cargo speed`, listed in `codspeed.yml` in the root, with the
  release build. The mode `simulation` counts the work of a simulated processor, so the noise
  of the CI machines does not matter, but it is not elapsed time; `cargo speed` stays for
  that. No dependency is added and the upload uses OIDC. A new script must also be added to
  `codspeed.yml`. The first run measured and uploaded all eight (`34ed553`). No code changed.

- **2026-12-24** — Added the job `coverage` to `ci.yml`, which sends the line coverage to
  Codecov, as the maintainer asked. It runs the tests and the conformance cases with
  `-C instrument-coverage` and writes `lcov.info` with the LLVM tools of the Rust toolchain,
  so no coverage tool is added. The upload signs in with OIDC, so the repository keeps no
  token. Tests, benchmarks and `crates/conformance` are left out. Measured locally: 88.3 % of
  the lines (`stdlib` 79 %, the lowest). The first upload worked (`6568ed3`, 88.4 %). No code
  changed.

- **2026-12-24** — Published the eleven crates on crates.io as `0.1.4`, from `5351902`,
  whose lint, Linux and Windows jobs passed in CI. crates.io accepted five new crates at once
  and then one every ten minutes, so it took an hour. The program installed with the command
  in the README passed 207 of 207 cases, and all links of the README on crates.io work. Corrected
  `CONTRIBUTING.md` and 0006, which said that a crate can never be deleted. Only
  documentation changed, so the other checks were not run again.
- **2026-12-24** — Prepared the crates for crates.io. `rustgroovy-cli` is now `rustgroovy`
  (the directory stays `crates/cli`), also in the release workflow, `cargo speed` and the
  conformance runner. The ten libraries have a version requirement, `=0.1.4`, and each
  package has links to `LICENSE`, `LICENSE-MIT` and `NOTICE`, which Cargo packs as files. The
  README has full addresses, because crates.io would resolve relative ones in `crates/cli`.
  `cargo publish --workspace --dry-run` built all eleven. The program built from the packed
  sources passed 207 of 207 cases. Packages do not contain the profile of the workspace, so
  without link-time optimization some benchmarks were 26 to 33 % slower; with the `--config`
  options in the README the speed is the same. No code of the program changed. fmt and clippy
  clean, 121 tests passed, 207 of 207 cases passed with the debug and the release build, also
  with `--always-collect`. Not run in CI yet.

- **2026-12-24** — Published `v0.1.4` on GitHub, after the maintainer approved it. Both
  programs passed 207 of 207 cases in the release workflow, also with `--always-collect`. The
  public files have the checksums of `SHA256SUMS`, and the Linux program passes the cases here
  too. It still needs no newer glibc than 2.17; newer symbols are weak. The Windows program has
  only run on the machines of GitHub.

- **2026-12-24** — Prepared version `0.1.4`: the version number and the release notes. Small
  scripts for each note were compared with `v0.1.3` and with Groovy. That narrowed one note:
  `==` of objects that contain themselves only works if the type of the property is their own
  class, as in Groovy. `docs/compatibility.md` now also names the difference for `boolean x`
  next to `Boolean isX()`. No code changed. On Linux: fmt and clippy clean, 121 tests passed,
  207 of 207 cases passed with the debug and the release build, also with `--always-collect`,
  and `cargo conformance verify` found no stale record. On one core, `cargo speed` is within
  2 % of `v0.1.3`.

- **2026-12-24** — Added objects of script classes and of `java.time` to `toJson`, and
  `JsonGenerator`, the third step of package 3. `Host::properties` lists the properties of an
  object, and `json.rs` writes every value with `JsonOptions`, which `JsonOutput` leaves at
  their defaults. New classes `JsonGenerator`, `JsonGenerator.Options` and
  `DefaultJsonGenerator` with their sections in `methods.txt`; names such as
  `JsonGenerator.Options` are found through the import of the outer class
  (`nested_in_library`). Of 1000 random scripts with class hierarchies and generators, 665
  print the same as in Groovy, 92 fail in both and 169 are refused. The other 74 differ for
  reasons that are older than this change, now under known limitations: 58 have methods that
  Groovy's compiler rejects, 14 a static getter that hides an inherited one, and 2 a
  `boolean` property next to `Boolean isX()`. New cases: `core/json_objects`,
  `core/json_generator`. On Linux: fmt and clippy clean, 121 tests passed, 207 of 207 cases
  passed with the debug and the release build, also with `--always-collect`, and `cargo
  conformance verify` found no stale record. Writing 200,000 maps takes about
  2 % longer than in `0.1.3` (0.66 s instead of 0.64 s for three times). Passed on
  Linux and Windows in CI (`7816c8c`).

- **2026-12-24** — Corrected two errors, the second step of package 3. `object.@name` of a field
  that the class does not declare itself throws a `MissingFieldException`
  (`Interpreter::missing_field`), which is no `MissingPropertyException`; `.@metaClass` is
  refused now. The message of a failed cast names the class of a `GString`, except for
  numbers and characters, for which Groovy converts it first (`cast_error`, `plain_text` in
  `convert.rs`). Closures in a `GString` also ran two or three times in a failed cast, now
  once. `.@` on values that are not of a script class stays refused. New cases:
  `errors/gstring_cast`, `errors/missing_field`. On Linux: fmt and clippy clean, 121 tests
  passed, 205 of 205 cases passed with the debug and the release build, also with
  `--always-collect`, and `cargo conformance verify` found no stale record. `cargo speed` is
  within 2 % of `f570c38`, except for `text`, which varies more. Passed on Linux and
  Windows in CI (`a989187`).

- **2026-12-24** — Added `@EqualsAndHashCode` and `@TupleConstructor`, the first step of
  package 3. The code that `@Canonical` used for them moved to files of its own, and the
  comparison with Groovy found three errors in it, which are fixed: `==` of objects that
  contain themselves overflowed the stack, arrays counted by identity in `hashCode()`, and a
  class with only a `Map` got a constructor that Groovy does not add. Of 800 random classes,
  757 give the same as in Groovy, 23 fail in both, 8 are refused, and 12 differ only in a
  `hashCode()` that depends on the identity of the object (with `callSuper`). New
  differences in `docs/compatibility.md`: default values that use an earlier parameter of a
  constructor are accepted, and `@Immutable` does not keep its first `hashCode()`; both are
  older than this change. New cases: `objects/equals_and_hash_code`,
  `objects/tuple_constructor`, `errors/equality_name`, `errors/tuple_name`,
  `errors/tuple_defaults`. On Linux: fmt and clippy clean, 121 tests passed, 203 of 203 cases
  passed with the debug and the release build, also with `--always-collect`, and `cargo
  conformance verify` found no stale record. Passed on Linux and Windows in CI (`f570c38`).

- **2026-12-24** — Published `v0.1.3` on GitHub, after the maintainer approved it. Both
  programs passed 198 of 198 cases in the release workflow, also with `--always-collect`. The
  public files have the checksums of `SHA256SUMS`, and the Linux program runs and passes the
  cases here too. With `chrono` it still needs no newer glibc than 2.17. The Windows program
  has only run on the machines of GitHub.

- **2026-12-24** — Prepared version `0.1.3`: the version number and the release notes. Small
  scripts for each note were compared with a build of `v0.1.2` and with Groovy. No code
  changed. On Linux: fmt and clippy clean, 121 tests passed, 198 of 198 cases passed with the
  debug and the release build, also with `--always-collect`, and `cargo conformance verify`
  found no stale record. On one core, `cargo speed` shows `calls` and `closures` 4 to 5 %
  slower than `v0.1.2`, `text` 4 to 6 % faster and the others within 2 to 3 %; the cause was
  not looked into. The release workflow has not built the program with `chrono` yet.

- **2026-12-24** — Corrected two differences from Groovy. Reading a property that only has a
  setter says `Cannot get write-only property` (`Interpreter::write_only`), also for files
  and for setters that `metaClass` added; with several setters it is refused, because Groovy
  throws different exceptions. Code outside of an inner class no longer gets the property of
  the object around it in that case. Records have no `getProperty` and `setProperty`, and one
  that they declare is not called for `record.name`. Affected: `interp`, `runtime`, `sema`,
  `stdlib`. New cases: `errors/write_only_property`, `objects/record_properties`. Of 1,275
  reads in random classes, 1,194 give the same as in Groovy and 79 are refused; the other 2
  come from the test setup. On Linux: fmt and clippy clean, 121 tests passed, 198 of 198
  cases passed with the debug and the release build, also with `--always-collect`, and `cargo
  conformance verify` found no stale record. `cargo speed` is within 3 % of `d7966cd`. Passed on
  Linux and Windows in CI (`86fdd8f`).

- **2026-12-24** — Added `LocalDate.now()`, `LocalTime.now()` and `LocalDateTime.now()`, with
  the new dependency `chrono` (technical decisions). `now(zone)` stays refused. Affected:
  `crates/stdlib/src/time.rs`, `Cargo.toml` and `THIRD-PARTY-LICENSES.md`. New case
  `core/current_time`, and a test of the command line that sets `TZ`. The time was compared
  with Groovy for 16 values of `TZ`; 13 give the same, and `GMT+3`, an empty value and an
  unknown name differ (`docs/compatibility.md`). On Linux: fmt and clippy clean, 121 tests
  passed, 196 of 196 cases passed with the debug and the release build, also with
  `--always-collect`, and `cargo conformance verify` found no stale record. Passed on
  Linux and Windows in CI (`d7966cd`), which does not check the time zone on Windows.

- **2026-12-24** — Added `@ToString` for classes and enums, and corrected the text of
  `@Canonical` and `@Immutable`: properties that only have a getter were missing, an object
  that contains itself overflowed the stack instead of showing `(this)`, and names with `$`
  were shown and were parameters of the constructor of `@Canonical`. Annotations of classes
  keep their arguments now (`ast::Annotation`). Affected: AST, parser and `sema`
  (`transform.rs`, new `transform/to_string.rs`). New cases: `objects/to_string`,
  `errors/to_string_name`. A test in `sema` that expected `@ToString` to be refused now
  uses `cache`. 1,620 random classes give the same as in Groovy. On Linux: fmt and clippy
  clean, 120 tests passed, 195 of 195 cases passed with the debug and the release build,
  also with `--always-collect`, and `cargo conformance verify` found no stale record. Passed
  on Linux and Windows in CI (`eaa967c`).

- **2026-12-24** — Added `@Field`, also `static` and `final`, with several variables and with
  a type that converts values. Affected: parser, AST, `sema` (new `field.rs`), and how the
  interpreter starts and writes shared variables. New cases: `core/field`,
  `errors/field_name`. A parser test that expected `@Field` to be refused now checks it
  inside a block. Of 600 random fields with assignments, 582 give the same as in Groovy, 12
  use something that is refused, and 6 differ in the known message about casting a
  `GString`. On Linux: fmt and clippy clean, 120 tests passed, 193 of 193 cases passed with
  the debug and the release build, also with `--always-collect`, `cargo conformance verify`
  found no stale record, and `cargo speed` shows no clear change from `0.1.2`. Passed on Linux and
  Windows in CI (`e645dc6`).

- **2026-12-24** — Added `?=` and `inspect()`, and corrected two differences from Groovy.
  A property with a capital letter (`file.Directory`) is found when it is read; setting
  one (`object.Size = 1`, `new Point(X: 1)`) was accepted silently and now throws
  `MissingPropertyException`. `getProperty('name')` only works on objects of script
  classes, closures and GStrings; on others, such as `5`, it throws
  `MissingMethodException`. Affected: parser, AST, `sema`, the bytecode compiler,
  `object.rs` and `stdlib`. New cases: `core/elvis_assignment`, `core/inspect`,
  `objects/capital_properties`. 4,000 random programs with `?=` and `inspect()` give the
  same as in Groovy, except 18 that call `inspect()` on a class, which is refused, and 12
  with the name of a `GString` in a cast message, which was wrong before too. On Linux: fmt
  and clippy clean, 120 tests passed, 191 of 191 cases passed with the debug and the
  release build, also with `--always-collect`, `cargo conformance verify` found no stale
  record, and `cargo speed` shows no change from `0.1.2`. Passed on Windows in CI (`07973f7`).

- **2026-12-24** — Published `v0.1.2` on GitHub, after the maintainer approved it. Both
  programs passed 188 of 188 cases in the release workflow, also with `--always-collect`.
  The archives contain the new licenses. The public files have the checksums of
  `SHA256SUMS`, and the Linux program runs. The Windows program has only run on the
  machines of GitHub.

- **2026-12-24** — Prepared version `0.1.2`: the version number and the release notes, whose
  behavior was compared with a build of `v0.1.1` and with Groovy. No code changed. Before
  that, a session of its own compared the rewritten functions with tag `jdk-27-ga` again
  and found nothing left to rewrite; it is a technical comparison by an AI agent, not legal
  advice. `v0.1.0`, `v0.1.1` and the history of Git still contain the old code. On Linux:
  fmt and clippy clean, 120 tests passed, 188 of 188 cases passed with the debug and the
  release build, also with `--always-collect`, and `cargo conformance verify` found no
  stale record. The archives with the new licenses are made by the workflow for the first
  time with this version.

- **2026-12-24** — `whole_months` in `crates/stdlib/src/time.rs` subtracts the months and
  takes one back if the last is not complete. The version of the entry below, with 32
  places for the days of a month, is as far as known also the calculation of OpenJDK; this
  comes from general knowledge, its source was not opened. `until` and `period_between`
  use the function. 4,000 random pairs of dates and of dates with times, with `Period` and
  eight units, give the same as in Groovy and as before. fmt and clippy clean, 120 tests
  passed, 188 of 188 cases passed, also with `--always-collect`, and `cargo conformance
  verify` found no stale record.

- **2026-12-24** — Rewrote `period_between`, `until` and `minus` in
  `crates/stdlib/src/time.rs` and `BitSet::reserve` in `crates/runtime/src/bits.rs`, because
  a comparison found that they followed the GPL source of OpenJDK closely or partly. The
  sources were the callers and types here and what Groovy 6.0.1 prints. The source of
  OpenJDK was not read, and the old bodies were not opened, but a search by mistake showed
  parts of three lines of the old `until`, about moving the date when the time of day is
  earlier; the new code does not do it that way. An AI agent did it, and what its training
  contained cannot be ruled out. Dates are now compared through `whole_months`, which gives
  every month 32 places for its days, and `until` counts whole days from nanoseconds first.
  `minus` and `reserve` could change little: Groovy shows that `Long.MIN_VALUE` is taken off
  in two steps, and `size()` shows how a `BitSet` grows. 111,628 expressions and sequences,
  written and random, give the same as in Groovy and as before, also in a debug build,
  except 26 that subtract `ERAS`, which stay unsupported. New cases: `core/date_spans`,
  `collections/bit_set_growth`. On Linux: fmt and clippy clean, 120 tests passed, 188 of 188
  cases passed, also with `--always-collect`, and `cargo conformance verify` found no stale
  record.

- **2026-12-24** — Rewrote `push_number` (now `Section::finish`), `resolve_time` and
  `resolve_date` in `time_format.rs`, because they followed the GPL source of OpenJDK. The
  sources were the documented behavior of `java.time.format`, the callers and types here,
  and what Groovy 6.0.1 prints. Neither the source of OpenJDK nor the old bodies were read;
  a review of the new code showed only its added lines. An AI agent did it, and what its
  training contained cannot be ruled out. Digits are now shared in one pass
  over the finished parts instead of while the pattern is read. New results that agree
  with Groovy: the messages for different hours, a text with only AM or PM (06:00 or
  18:00), and times with an hour but a missing part, which are not checked. For the last
  one and for a text with only seconds, `resolve` changed in two places; the latter is
  now refused, as its message was wrong. 32,468 texts and patterns, most of them random,
  were compared with Groovy: none differs, about 5 % are refused, and nothing that agreed
  before is refused or differs now. New case `core/date_resolving`. On Linux: fmt and
  clippy clean, 120 tests passed, 186 of 186 cases passed, also with `--always-collect`,
  and `cargo conformance verify` found no stale record. One run of the cases next to two
  others exceeded the 10 s of `objects/property_sites`; five runs alone passed.

- **2026-12-24** — Compared this file with the repository and corrected the license, the
  last pushed commit and the error for `[x] as Set contains x`; added the license risk in
  `time_format.rs`, which was only known from earlier work and was not checked again. No
  code changed. On `90318e0`, on Linux: fmt and clippy clean, 120 tests passed, 185 of 185
  cases passed, also with `--always-collect`, and `cargo conformance verify` found no
  stale record.

- **2026-12-23** — Shortened `README.md`: no uninstalling, no links to the finished roadmap
  and the first plan, no commands that `CONTRIBUTING.md` has. The related projects became
  credits, together with Apache Groovy. Documents only, no checks were run.

- **2026-12-23** — `README.md` starts with a banner, `assets/rustgroovy-banner.jpg`. The
  maintainer had it and the logo in it made with Gemini. The logo combines the logos of Rust
  and Apache Groovy, which are trademarks of others; no permission has been asked for. The
  release archives contain `README.md` but not the picture. No checks were run.
  The picture was then enlarged from 1493x640 to 2986x1280 with Upscayl (digital-art-4x).

- **2026-12-23** — `README.md` now says that the conformance cases cover supported
  features and do not measure how much of Groovy is supported. That share has never been
  measured. Documents only, no checks were run.

- **2026-12-23** — Added `CODE_OF_CONDUCT.md`, `LICENSE-CC-BY-4.0` and
  `LICENSE-MIT`. The documentation is now under
  CC-BY-4.0, and the code under MIT or Apache-2.0, except for the files in `NOTICE`, which stay
  under Apache-2.0 only (0006). `NOTICE` now names `json.rs`, which was missing. Release
  archives will contain the new licenses; that line of the workflow has not run yet.

- **2026-12-23** — Published `v0.1.1` on GitHub, after the maintainer approved it. Both
  programs passed 185 of 185 cases in the release workflow, also with `--always-collect`.
  The public files have the checksums of `SHA256SUMS`, and the Linux program runs. The
  Windows program has only run on the machines of GitHub.

- **2026-12-23** — Rewrote `README.md`:
  installation by system, features, command line, a table of speeds and contributing. Its
  example gives the same output in Groovy, and the commands for the Linux archive and
  for `cargo install --git` were run. The speeds are medians measured on this computer the same day.
  No code changed. The archives of `v0.1.1` contain the README before this.

- **2026-12-23** — Prepared version `0.1.1`: the version number and the release notes. No
  code changed. The syntax it adds (`a9257f9`) passed on Linux and Windows in CI, 185 of
  185 cases, also with `--always-collect`.

- **2026-12-23** — Added the syntax that scripts miss most: static imports, `switch` as a
  value and with arrows, records, and annotations without an effect here, including
  `@CompileStatic`. A static import is replaced by the member of its class while names are
  resolved, if nothing closer has it; `statics.txt` says which members library classes
  have. A `switch` as a value is a block whose `yield` leaves it. Also fixed:
  `new AssertionError('text')` was refused, and `A.superclass` threw an exception of the
  script instead of being refused. Checked with 523 small scripts: 431 give
  the result of Groovy and 70 are refused. The other 22 are code that Groovy does not
  compile, other messages, and the differences of static code. The snippets give the same
  results with `--always-collect`. `cargo speed` is within 5 % of `003e97c`. Not run on
  Windows and macOS.

- **2026-12-23** — Published `v0.1.0` on GitHub, after the maintainer approved it. The
  public files have the checksums of `SHA256SUMS`, and the Linux program runs. The
  Windows program has only run on the machines of GitHub.
- **2026-12-23** — Release step 3: the date in `CHANGELOG.md` and a download section in
  the README. Before that, the release workflow ran on GitHub by hand
  (`7d68e1e`): both programs pass 181 of 181 cases, also with `--always-collect`. The
  Linux program asks for glibc 2.17 only, started on Debian 12 and Fedora 41, and is as
  fast as one built here (within 5 %).
- **2026-12-23** — Release step 2: the workflow `release.yml`. The Linux program is
  built in the image `manylinux_2_28`, because a program built on a current system
  asks for its C library (glibc 2.34, and optionally 2.39); it should start with
  glibc 2.28 or later. The Windows program contains the C runtime of Microsoft, so
  that it needs no other DLL. Both run all conformance cases as release builds, which
  CI did not do. The steps for Linux, the archive, the check of the tag and the notes
  were run here, with another image and without GitHub. Not tried yet: the
  workflow on GitHub, the real image and everything on Windows.
- **2026-12-23** — Release step 1: version `0.1.0`, `CHANGELOG.md` and
  `THIRD-PARTY-LICENSES.md`. The maintainer keeps the name `rustgroovy` despite the
  trademark policy of the ASF (0006); the README now says at the top that the project
  is independent. The licenses come from `cargo tree` and the packages themselves: 34
  offer Apache-2.0, `memchr`, `strsim` and `zmij` are used under MIT. No code changed.
- **2026-12-23** — Fixed which method `f(null)` calls. All number classes are equally
  far from null, and Groovy then drops a method that accepts more than another. `Float`
  does not count as accepting `BigInteger` and `BigDecimal` there, and where two accept
  each other (`Double` and `BigDecimal`, `Integer` and `BigInteger`) the first one is
  dropped. "First" is the order of Groovy: superclasses first, then by the names of
  the result and the parameters (`sorted_by`); constructors keep their order. Calls that
  Groovy finds ambiguous are refused. `String.valueOf` of null that is cast to a number,
  `Character`, `Boolean` or `char[]` throws `NullPointerException` now. The rules come from
  the compiled `MetaClassHelper`, `MetaClassImpl` and `CachedMethod`; about 1,450 calls
  with null show no difference. `cargo speed` is within 3 % of `e5e781e`. New case:
  `objects/null_arguments`.
- **2026-12-23** — Added array types: `int[] a`, `String[][]` for variables,
  parameters, fields and results, `new int[3]`, `new int[2][]`, `new int[]{1, 2}`,
  `as int[]`, casts, `instanceof`, `case int[]`. The rules come from the compiled code
  of Groovy and from about 16,800 small probes: 15,770 gave the same result, 1,040 were
  refused. Of the 22 others, 12 concern numbers in a `Boolean[]`, 7 the identity of
  objects (sorting arrays of arrays is refused since) and 3 the text or kind of an error.
  Method choice treats an array as Groovy does (a last
  parameter of an array type also takes single arguments). Also: the text of array types
  in a failed `assert` with a message, `clone()` and `Cloneable` for arrays, and
  `String.valueOf(char[])`. Reading and setting an item was 20 times slower than in a
  list at first and got a short path; a sieve up to 2,000,000 takes 1.0 s (Groovy
  1.1 s). `cargo speed` is within 4 % of `925ac4d`. New cases: `core/array_types`,
  `objects/array_parameters`, `jvm/array_types`.
- **2026-12-23** — Fixed the choice of methods for arguments that are written as
  casts. Groovy looks at the class of the cast, not of the value: this concerns
  `(byte) 1`, but also `(String) null` and `(Exception) error`, in calls of methods,
  closures, constructors, `super` and Java classes. Only calls on objects of script
  classes and of script methods try again with the value. The interpreter keeps the
  casts of running calls in `casts`, by their place on the stack. Library classes are
  `Serializable` now; before, `'a' instanceof Serializable` was false and a method
  with such a parameter was not found. Checked against the compiled
  `MetaClassHelper` of Groovy, with 3,289 pairs of parameter types and 8,064 random
  calls; the only differences left are two with null, listed under known
  limitations. `cargo speed` is within 4 % of `669e1ed`. New cases:
  `objects/cast_arguments`, `objects/serializable`.
- **2026-12-23** — Phase 7 step 6, and the end of the phase. Three scripts were
  written for libraries that come with Groovy: file checksums (`commons-codec`), a
  configuration as YAML and JSON (`snakeyaml`, `gson`) and command line options
  (`commons-cli`). None ran at first. The maintainer chose to add everything that they
  needed, and to close the phase only when they pass unchanged:
  `args`; `getBytes()`, `bytes` and `new String(...)`; Java collections of other
  classes, which stay in the JVM (`interp/src/java_collections.rs`); classes inside of
  imported classes; static methods of interfaces such as `List.of`; a class where
  Java takes a `Type`. All three now give the output of Groovy with Java 17, 21 and
  27, in 0.07 to 0.14 s (Groovy 0.9 s). They need JAR files that are not in the
  repository, so they are not part of it or of CI; the maintainer agreed to that.
  Also compared: 2,980 small scripts with 20 collections (two differences, both the
  identity hash code) and 400 random programs (none). `cargo speed` is within 4 % of
  `dc87206`. New cases: `core/bytes`, `jvm/other_collections`.
- **2026-12-23** — Phase 7 step 5: Java code can call closures, through any interface
  with one abstract method, and closures can call Java again. New
  `crates/jvm/src/closures.rs`. The JVM runs with `-Xss16m` for nested calls. 720
  small scripts and 300 random programs that change the same collections inside of
  callbacks: the only differences left are the class name of a closure in messages,
  and results of the test setup. About 9 µs per callback: 200,000 take 1.8 s (Groovy
  0.8 s). Sorting 20,000 items with a closure first took more than 40 s, because each
  comparison sent the whole list; now only changed items are sent, and it takes 3.7 s
  (Groovy 0.9 s). `cargo speed` is within 5 % of `dc87206`. One new case.
- **2026-12-23** — Phase 7 step 4: scripts can catch what Java code throws, throw
  exceptions of Java classes, and pass exceptions in both directions. Exceptions that
  exist here are shared like collections, the others stay in the JVM. An error in
  the bridge itself still ends the script. 741 small scripts: the only differences
  come from the test setup, where Groovy ran several scripts in one JVM. 100,000
  exceptions thrown and caught take 1.2 to 1.3 s (Groovy 1.0 s). `cargo speed` is
  within 3 % of `dc87206`. An older wrong result is fixed: exceptions created from a
  number, such as `new IndexOutOfBoundsException(3)`, had the number as their
  message; constructors that Groovy does not have are now refused. Two new cases.
- **2026-12-23** — Phase 7 step 3: properties, fields and constants of Java classes,
  and lists, maps, sets, arrays and string builders that both sides can change. New
  `crates/jvm/src/shared.rs`; `Heap` marks what may have changed; the JVM starts with
  `--add-opens=java.base/java.util=ALL-UNNAMED` to read how collections are stored.
  Unused Java objects are released, which was planned for step 4, because calls
  with new lists became slower and slower without it. About 3,900 small scripts and
  240 random programs that change the same collections from both sides: no
  difference left that comes from the bridge except the identity of strings.
  100,000 calls with a new list take 0.76 s (Groovy 0.80 s), 100,000 writes and reads
  of a property 0.73 s (0.78 s), 300,000 objects from named arguments 3.3 s (0.9 s).
  `cargo speed` did not change by more than 4 %. Also: `toArray()`, setting items of
  `Arrays.asList`, and the text of `char[]`. Older wrong results that this showed and
  that are fixed: `toSorted()` of a `TreeMap`, and `toList()`, `toSet()`, `take` and
  `drop` of a `StringBuilder`. Four new cases.
- **2026-12-23** — Phase 7 step 2: scripts can use Java classes with
  `--classpath`. New crate `jvm` (the process and its protocol, `Bridge.java` and its
  embedded class) and `crates/interp/src/java.rs`. A Java class is a `Definition`
  with `is_java`, and an object an `Instance` with its number in the JVM, so most
  operators needed no new code. Everything that cannot cross over yet is refused.
  248 expressions with a Java test library: 192 same as Groovy, 53 refused, the
  time of day differs, and 2 show an older bug in the choice of methods (see Known
  limitations). Found on the way: `<=>` of script objects returned what `compareTo`
  gave instead of -1, 0 or 1; fixed. A script with one call of `commons-codec`
  takes 41 ms (Groovy 627 ms), 200,000 calls of `Random.nextInt` 756 ms (Groovy
  772 ms). `cargo speed` did not change by more than 5 %. Three new cases; those in
  `tests/conformance/jvm` and two tests need Java 17. CI installs it with
  `actions/setup-java` and compares `Bridge.class` with its source. `tempfile` is
  now also a dependency of the program, for the directory from which the JVM loads
  the class.
- **2026-12-23** — Phase 7 step 1: prototype of the JVM bridge, a Rust program and
  a Java program of about 120 lines each outside the repository. It called
  `commons-codec`, and handled library errors, a missing class, nested closures,
  output order, a stack overflow in Java and the end of the JVM. With Java 17, 21
  and 27 the first result took 36–47 ms and calls 4–9 µs, within the limits. So the
  JVM gets a process of its own instead of JNI (`docs/adr/0008`), which also needs
  no unsafe code. `docs/architecture.md` claimed a value kind reserved for foreign
  objects, which never existed; corrected. Only documents changed.
- **2026-12-23** — Phase 6 closed by the maintainer. All code runs as bytecode with
  unchanged results, and the tree walker is gone, as the roadmap asked. Only
  documents changed.
- **2026-12-23** — Types of both results of `?:`. Groovy converts them to a common
  number type, but its compiler knows the types of operators only in the classes
  of closures (`OptimizingStatementWriter.OptVisitor`): with an `int v`,
  `true ? v + 1 : 1.5d` is `4.0` in a closure and `4` elsewhere, and
  `true ? -v : 1.5d` the other way round. The entry below and the earlier known
  issue missed that this depends on the closure. Fields were wrong too:
  `true ? f : 1.5d` converts an `int f`, `this.f` does not. `Resolver::known_class`
  in `sema` now follows these rules; `hir::Field::is_property` says which fields
  subclasses see. New case `core/conditional_operations`. 2,731 of 2,749 small
  expressions print the same as Groovy 6.0.1, the other 18 are refused; of 1,300
  random programs 1,045 printed the same, 13 differed in exceptions or hash codes,
  and the others were refused or not compared. `cargo speed` is unchanged.

- **2026-12-23** — Null in captured variables with a primitive type. Groovy keeps a
  variable such as `double d` as an object once a closure uses it, so it can be
  null; here it became `NaN`, a `boolean` false, and other types threw. `sema` now
  gives such a declaration the class of the object (`Resolver::declaration`),
  except for a constant null and for a declaration without a value. Parameters,
  loop variables, `def (int a, b) = ...` and fields stay primitive, as in Groovy.
  Values convert to `Boolean` by their truth now, which was refused before. New
  case `closures/captured_primitives`. About 770 small uses were compared with
  Groovy 6.0.1; what still differs is not about this rule. Of 1,700 random
  programs 1,350 printed the same, 18 differed in exceptions or hash codes, and
  the others were refused or not compared. `cargo speed` is unchanged.

- **2026-12-23** — Phase 6 step 12: final comparison with Groovy 6.0.1. Medians of
  3 runs with the start of the JVM, `d0b1434` (before phase 6) → `38d3e53` → now |
  Groovy: `fib(32)` 2.13 → 0.86 → 0.24 s | 0.98; 20 million rounds of a loop 2.78 →
  1.77 → 0.70 | 1.14; 6 million method calls 2.37 → 1.05 → 0.39 | 0.96; 2 million
  map updates 3.62 → 2.07 → 1.63 | 1.21; `each` over 5 million numbers 0.55 → 0.31 →
  0.25 | 1.35; `groupBy`, `findAll` and `sort` 0.53 → 0.50 → 0.45 | 1.34; start 1 ms |
  1.0 s. Only the map updates are slower than in Groovy.
  Random programs of the whole language were compared with Groovy itself. They
  found errors in the parser, some of them silent: `as` and `instanceof` had the
  level of `<`, so `3 > 2 as String` was `"true"` instead of `false`; `(a) + -2 ** 2`
  read the `-` after `**`; `x as Integer < y` and `(m.a) + 1` were refused. New
  case `core/type_operators`. After the fixes about 1,600 programs with classes,
  methods and default values and 2,700 expressions without parentheses printed
  the same; the remaining differences are listed in `docs/compatibility.md`. CI for
  `3cf0f0a`: lint, Linux and Windows passed (160 cases, also with
  `--always-collect`); the macOS job was cancelled without a machine.

- **2026-12-23** — Default values that change or capture a parameter: `def f(a, b =
  (a = 5)) { a }` gave 5 for `f(1)`, and Groovy gives 1. The rule comes from the
  bytecode of Groovy's `Verifier`: the method for fewer arguments evaluates the
  default values and calls the one with all parameters, so default values share
  variables that the code gets copies of. Defaults that other defaults use become
  variables and are evaluated first, in the order of their first uses in the
  source. `sema` notes these uses (`hir::Default::uses`, `Scope::watch`), and
  `Interpreter::add_defaults` follows the rule for methods, closures and
  constructors. New case `core/default_values`. 185 calls printed the same as Groovy
  6.0.1, also with `--always-collect`. Speed: `cargo speed` is unchanged; a loop of
  a million calls that use a default value takes 258 ms instead of 221. CI for
  `6d57e98`: lint, Linux and Windows passed (159 cases, also with
  `--always-collect`); the macOS job was cancelled without a machine.

- **2026-12-22** — Phase 6 step 11: the remaining expressions run as bytecode
  (literals of lists, maps and GStrings, ranges, conversions, regex operators,
  `in`, `instanceof`, closures, `.@`, `.&`, `*list` arguments, computed names,
  calls of interfaces, conditions of `assert`), and the tree walker is removed.
  Rare expressions share the instructions `Apply` and `CallSpecial`. The default
  value of a parameter is a body of its own in `sema` now. Medians of 7 runs on
  one core, `38d3e53` → `aaf656b` → now: calls 74.5 → 23.4 → 22.9 ms, closures
  122.4 → 86.6 → 83.4, decimals 198.9 → 170.7 → 168.0, lists 165.7 → 97.2 → 96.8,
  loop 293.2 → 96.7 → 98.3, maps 208.7 → 178.7 → 173.6, objects 103.4 → 38.6 →
  39.2, text 143.4 → 127.2 → 123.2; a script of the moved expressions 558.1 → 544.9
  → 481.8. Fixed on the way: values that are spread (`[a(), *b(), c()]`) are
  evaluated after all others, as in Groovy; and some values of expressions were
  collected while they were in use, which random programs with
  `--always-collect` showed in `38d3e53` and `aaf656b`. New case
  `core/evaluated_parts`. About 6,100 random programs gave the results of
  `38d3e53`, except where that crashed or printed an identity hash; 5,500 of them
  ran with the final version. CI for `aaf656b`: lint, Linux and Windows passed (158
  cases, also with `--always-collect`); the macOS job was cancelled without a
  machine.

- **2026-12-22** — Phase 6 step 10: properties, `x[i]`, their updates such as
  `a.b += 1` and `a[i]++`, `?:` and `this` run as bytecode, and shared variables
  and fields have instructions of their own. Medians of 9 runs on one core,
  `38d3e53` → `1276dde` → now: objects 105.8 → 42.7 → 38.5 ms (2.7× faster than
  `38d3e53`), closures 131.3 → 108.1 → 90.7 (1.4×), so the condition of 1.3× for
  going on is met; maps 211.7 → 204.5 → 185.4, lists 162.5 → 98.7 → 97.9, decimals
  210.2 → 180.9 → 176.7, text 145.8 → 132.6 → 129.9, calls 74.9 → 22.2 → 22.9, loop
  293.0 → 97.2 → 95.6. A script of only properties and indexes: 546.9 → 534.3
  → 143.4. Also fixed an older crash that random programs found: reading a
  property of the items of a list that contains itself (`list.name`) used up the
  stack of the thread; it throws `StackOverflowError` now, as in Groovy. New case
  `objects/property_sites`. About 8,700 random programs of properties, calls and
  statements gave the results of `38d3e53`, also with `--always-collect`; 4,800 of
  them ran with the final version, 17 hit a limit and were not compared. CI for
  `1276dde`: lint, Linux and Windows passed (157 cases, also with
  `--always-collect`); macOS had no machine yet.

- **2026-12-22** — Phase 6 step 9: calls of methods on objects, of closures, of
  `super` and of constructors run as bytecode. Calls of methods and closures of
  the script stay in the machine where the arguments fit as they are, and
  closures that library methods call are entered with less copying. Medians of 9
  runs on one core, `38d3e53` → `9e55cd7` → now: objects 107.0 → 91.1 → 41.9 ms,
  closures 128.2 → 134.8 → 105.6, lists 170.3 → 131.9 → 101.0, calls
  78.7 → 21.7 → 23.3, loop 294.2 → 96.0 → 95.8, decimals 200.5 → 167.7 → 169.9,
  text 147.1 → 135.9 → 133.0, maps 211.8 → 203.3 → 202.2. `calls` is 7% slower
  than in `9e55cd7`, as each call now also keeps the closure, `this` and class.
  Also fixed an older crash that random programs found with `--always-collect`:
  the tree walker did not keep temporary GStrings alive while an operator, cast,
  match or `?:` ran a `toString()` of the script. New case
  `objects/call_sites`. About 7,800 random programs of classes, closures and
  calls and 2,100 of statements gave the results of `38d3e53`, also with
  `--always-collect`, except one, where `38d3e53` had that crash; about 80 hit
  the time limit or a stack overflow and were not compared. 3,300 of them ran
  with the final version. CI for `9e55cd7`: lint, Linux and Windows passed (156
  cases, also with `--always-collect`); the macOS job was cancelled, as before.

- **2026-12-22** — Phase 6 step 8: `for (x in y)`, `switch`, `try`, `throw`,
  `assert` and multiple assignment run as bytecode, and the tree walker for
  statements is gone (`exec.rs` keeps only helpers). The REPL runs as bytecode
  too. Medians of 7 runs on one core against `38d3e53`: calls
  74.2 → 20.5 ms, loop 283.8 → 92.9, lists 159.0 → 123.9, decimals 192.2 → 162.0,
  objects 102.5 → 87.6, text 139.7 → 129.8, maps 203.2 → 195.6, closures
  123.6 → 128.8 (4% slower, within the limit of 5%). A script of only these
  statements takes 19% less time. `lists` is a few percent
  slower than in `5261b08`, and `closures` too: entering a closure does a little
  more. New case `core/leaving_blocks`. About 14,500 random programs of nested
  statements (4,000 of them with the final version) gave the results of `38d3e53`, also with `--always-collect`; 24 of
  them reached the time limit and were not compared. CI for
  `5261b08`: lint, Linux and Windows passed; macOS had no machine yet.
- **2026-12-22** — Fixed a crash when a `BigDecimal` with more than 65,534
  digits after the point is turned into text, for example
  `(1.5 ** 70000).toString()`: the zeros in front came from a `format!` width,
  which ends at 65,535. Random programs of step 7 had found it; it was older than
  that. `core/decimal` covers it, and 52 probes around the limit gave the results
  of Groovy. CI for `2193d56`: lint, Linux and Windows passed (155 cases, also with
  `--always-collect`); the macOS job was cancelled, as before,
  because no machine was free.
- **2026-12-22** — Phase 6 step 7: first part of the move to bytecode. New:
  `bytecode.rs` (compiler) and `machine.rs` (register machine) in `crates/interp`.
  Used for main statements, methods, closures, constructors and initializers.
  Calls between script methods no longer use the stack of the thread; they count
  as 2 KB of it. Medians of 7 runs on one core against `38d3e53`: calls 72.1 → 20.0
  ms (3.6×), loop 282.5 → 92.8 ms (3.0×), lists 1.34×, decimals 1.18×, objects 1.16×,
  text 1.06×, maps 1.04×, closures 1.01×. New case `core/evaluation_order`. About
  18,000 random programs with functions, closures, classes, loops, `switch` and
  `try` gave the results of `38d3e53`, except that endless recursion ends at
  another depth, as the calls take another amount of stack; a few dozen that
  reached the time limit were not compared. They also found an old crash, listed
  under known limitations.
- **2026-12-22** — Phase 6 step 6: decided to move to register bytecode in parts
  (`docs/adr/0007`), because the prototype was well above the 1.5× that the roadmap
  asked for. It will live in `interp`; the crates `bytecode` and `vm` that
  `docs/architecture.md` had foreseen are dropped. The roadmap now closes phase 6
  when all code runs as bytecode. Only documents changed, so no checks were run.
- **2026-12-22** — Phase 6 step 5: bytecode prototype, written in a copy of
  `38d3e53` and not added to the repository. It compiles script methods and the main
  statements to register code; everything it does not cover, closure bodies and
  class methods included, still runs through the tree. Medians of 9 alternating
  runs against `38d3e53`: calls 112.8 → 18.3 ms (6.2×), loop 322.9 → 89.9 ms (3.6×),
  decimals 1.23×, maps 1.08×, objects and text 0.98×, lists 0.93×, closures 0.92×. The
  cause of the small losses was not looked into. Same results: conformance 154/154
  (also with `--always-collect`), and 13,000 random programs with numbers,
  variables, loops and calls gave the output and errors of `38d3e53`, except
  for 4 that reached the time limit (3 of them in every run). Not solved in the
  prototype: calls inside bytecode are limited to a fixed 8,000 levels, and the
  REPL still uses the tree.
- **2026-12-22** — Phase 6 step 4 (`38d3e53`). Less repeated work: found
  methods are kept, a single fitting method needs no choice and no allocation,
  `map[key]` goes straight to the map, and common integer operations (`%`, `++`,
  `==`, mixed `int` and `long`) take a short path. Against `9b114c8` (medians of
  5 runs) they take less time: objects 46%, calls 37%, loop 37%, maps 31%,
  closures 29%, lists 16%, decimals 7%, text 3%; 27% on average. Against `141398d`,
  before step 3, it is 40% on average. Behavior is unchanged: the new case
  `objects/repeated_calls` and about 11,000 older probes give the same results.
- **2026-12-22** — Phase 6 step 3 (`9b114c8`). Release builds use fat LTO
  and one codegen unit. In the first trial method calls got slower: not from LTO
  but from the single unit, which compiled a loop worse that compared the name of
  every library method at each call. `crates/runtime/src/methods.rs` now looks
  them up by name. Against `141398d` (medians of 7 runs) all eight benchmarks are
  faster, by 17% on average: calls 30%, objects 23%, lists 18%, text 17%, closures
  16%, maps 14%, decimals 10%, loop 7%. The program is 20% smaller (4.0 MB) and
  starts as fast as before. The conformance cases also pass with the release
  build, and about 11,000 older probes give the same results.
- **2026-12-22** — Hash maps and sets have the order of Java (`141398d`).
  `HashMap + map`, `HashSet + x`, `HashSet | x` and `toSet() + x` returned the
  linked class with new items last; they now return the same class as Groovy, in
  the order of the hash codes. `new HashMap(map)` and `new HashSet(list)` took
  twice as many buckets as Java for 3, 6, 12, 24, ... entries, and `putAll` or `<<`
  on an empty `HashMap` always took 16, so larger maps could have another order.
  Adding to the `keySet()` of a sorted map is now refused, because the result would
  be a `TreeSet`; it had a wrong order before. New case `collections/hash_order`.
  1,322 new probes: the only differences are class names listed under known
  limitations.
- **2026-12-22** — Sorted maps find keys like Java (`8a7b2ff`). `get`,
  `containsKey`, `remove`, `putIfAbsent`, `merge`, `in`, `keySet().removeAll` and the
  like used `equals` and `hashCode`, so `treeMap[1.00]` missed the key `1.0`, and
  `putIfAbsent` overwrote its value. `map.sort()` and `new TreeMap(map)` kept both
  of two keys that `compareTo` calls equal. `==` of maps now looks for the keys in
  both directions, as Groovy does. Null and keys of other classes no longer give
  a silent null: null throws `NullPointerException`, other classes are refused.
  Sorting now puts `-0.0d` before `0.0d`, while `min` and `max` take them as equal and
  ignore `NaN` after the first item. Found on the way and fixed: comparing
  temporary maps, lists or entries whose items have an `equals` or `hashCode` in the
  script (`f() == g()`) could crash the interpreter when memory was collected.
  New cases `collections/sorted_maps` and `collections/temporary_values`. About
  8,000 new probes: no difference is new; the remaining ones are listed under known
  limitations. `cargo speed` is unchanged.
- **2026-12-22** — Phase 6 step 2 (`439b187`). New: `cargo speed` with
  eight scripts in `crates/cli/benches/speed`, and the test
  `crates/interp/tests/growth.rs`. On the code of `b0673f6` the test finds 27 slow
  operations: `first()`, `last()`, `take` and parts of lists, ranges, arrays, sets
  and views; `find` and `any` of a `HashSet`; reading a single character of a
  long string or `StringBuilder`. All are fixed. Adding to a `TreeMap`,
  `map.sort()` and `map.toSorted()` also took quadratic time (sorting 40,000
  entries: 886 → 32 ms). `first()`, `head()` and `take(n)` now ask an iterator of
  the script only for the items they need, like Groovy; with an endless iterator
  they never returned before (new case `objects/iterators`). 1,256 new probes
  behave as before the change; 89 of them differ from Groovy 6.0.1 for older
  reasons, now listed under known limitations. `cargo speed` shows no benchmark
  slower than `b0673f6`.
- **2026-12-22** — Phase 6 step 1 (`b0673f6`). `list.get(i)`,
  `getFirst()`, `getLast()`, `subList(...)[i]`, and `append`, `<<`, `length()` and
  `isEmpty()` of a `StringBuilder` no longer copy the whole list or text. The
  copy in `get` came with `d0b1434`. 40,000 calls of `get` went from 0.628 to
  0.011 s and 40,000 appends from 0.316 to 0.008 s; the other benchmarks are
  unchanged. Changed `list.rs`, `index.rs` and `string.rs` of `crates/stdlib`.
  264 probes of the changed methods behave as before and never differ from
  Groovy 6.0.1 (24 unsupported).
- **2026-12-22** — `subList` and `BitSet`, which finishes phase 5. The maintainer
  had left them out of step 6 and then approved them, because two of the ten scripts needed them; all ten equal Groovy now and
  `pending.txt` is empty. New `crates/runtime/src/bits.rs` and
  `crates/stdlib/src/bits.rs`, `Object::SubList`, two sections in `methods.txt`,
  and the cases `collections/sub_list` and `collections/bit_set`. Also fixed:
  methods such as `map.keySet().getFirst()` were reported as missing instead of
  unsupported; `list.iterator().class` gave the interface; and
  `list.removeIf { list.clear() }` crashed the interpreter. Compared with
  Groovy 6.0.1: 581 probes of `subList` (534 equal, 42 unsupported, 5 differ:
  four times the order of equal suggestions or an internal error of Groovy, once
  the known issue about `unique`) and 338 of `BitSet`, 120 of them random
  programs (313 equal, 25 unsupported).
- **2026-12-22** — Phase 5 step 6, realistic scripts. Ten
  scripts in `tests/conformance/scripts`; eight equal Groovy, two are pending.
  Added what they and the approved plan needed: `assert` with a message,
  variable arguments, closures as Java interfaces, computed member names
  (`obj."$name"`), `List` and `Map` properties in `@Immutable` classes,
  `RoundingMode` with `setScale` and `divide`, `new BigDecimal(text)`, three
  locales, `System.getProperty` and `lineSeparator`, constructors of the common
  collections, more `File` methods, `is…` getters as properties, and `property`
  of a `MissingPropertyException`. Older bugs found on the way and fixed:
  `[1] + array`, `contains`, `clone`, `indices` and indexes out of range of
  arrays; `g(['x', 'y'])` calling `g(String, String)` and static calls wrongly
  unpacking lists; the evaluation order of property assignment; and class names
  in "Could not find matching constructor". Eleven other new cases
  (`errors/assert_message`, `errors/missing_property_name`, `core/varargs`,
  `core/arrays`, `core/directories`, `core/computed_names`, `core/rounding`,
  `core/system_and_locale`, `objects/closure_interfaces`,
  `objects/immutable_collections`, `collections/creation`) and one new unit
  test. README, roadmap and compatibility updated; the call-site cache that
  never existed was removed from `docs/architecture.md`. Timings against
  `7566a8c`: fib 0.755 → 0.826 s, loop 1.492 → 1.475 s, properties
  1.294 → 1.306 s.
- **2026-12-22** — A missing file gives `(No such file or directory)` on every
  system, as `File` follows the rules of Linux on Windows too. This was the
  cause of the failing Windows CI since `b15fef1`. One new unit test; changed
  only `crates/stdlib/src/file.rs`. fmt, clippy, tests and conformance pass on
  Linux; Windows can only be confirmed by CI.
- **2026-12-22** — Phase 5 step 5, `java.time`: `LocalDate`, `LocalTime`,
  `LocalDateTime`, `Duration`, `Period`, `DayOfWeek`, `Month`, `ChronoUnit`,
  `DateTimeFormatter` (patterns and seven ISO constants) and three exceptions,
  with Groovy's operators, ranges, `upto`/`downto` and properties; these types
  in `@Immutable` classes; enum constants in `toJson`. New
  `crates/runtime/src/time.rs`, `crates/stdlib/src/time.rs` and
  `time_format.rs`; `Object::Time`; new sections in the class and method
  tables. Older bugs found on the way and fixed: text was not converted to an
  enum (`Color c = 'RED'`); a setter was skipped when the value needed a
  conversion; `findAll` on an array returned an array instead of a list; class
  names outside the common packages were shortened in "No signature of method";
  a list cast to an enum gave another error or null; and named arguments could
  be collected while a setter ran. Eight new conformance cases (`core/dates`,
  `core/durations`, `core/date_format`, `objects/enum_conversion`,
  `objects/setter_conversion`, `errors/date_invalid`,
  `errors/date_format_field`, `errors/date_unparseable`) and six unit tests.
  Compared with Groovy 6.0.1: about 1,100 written probes and 7,600 random
  expressions; no differences are left except the `getProperty` one listed
  under known limitations. Timings of fib, loop and property writes unchanged
  against `240d923`.
- **2026-12-21** — Phase 5 step 4, `groovy.json`:
  `import groovy.json.*`; `JsonSlurper.parseText`/`parse(File)` giving
  `LazyMap` and Groovy's number classes and error messages; `JsonOutput.toJson`
  and `prettyPrint`; `JsonBuilder` with closures, maps, lists, `call`,
  `toString`, `toPrettyString`, `content`; `groovy.json.JsonException`; a
  refused-on-change `java.util.Arrays$ArrayList` for builder calls with
  several arguments. New `crates/stdlib/src/json.rs`; changes in `runtime`
  (classes, `Object::Json`), `sema` (package list), `interp` (constructors,
  builder calls) and the generated class and method tables. Four new
  conformance cases (`core/json_slurper`, `core/json_output`,
  `dsl/json_builder`, `errors/json_malformed`) and three unit tests. Checked
  against Groovy 6.0.1 with 752 one-off scripts, including 400 random valid
  and broken JSON texts: 615 identical, 136 refused as unsupported (2 of them
  also rejected by Groovy's parser), 1 differing only in a closure's identity
  hash; the same with
  `--always-collect`. fmt, clippy, tests and conformance pass; fib, loop and
  collect timings unchanged against `36ac39f`.
- **2026-12-21** — Added this file from the repository, `git log`, the docs
  and a test run. No code or configuration changed.
- **2026-12-19** — Phase 5 steps 1–3: `printf`/`String.format`
  (`a766329`), imports (`b9268f5`), `java.io.File` and per-case working
  directories in the conformance runner (`b15fef1`). Phase 4 completed:
  traits (`28e42cc`), `@Canonical`/`@Immutable` (`277fb03`), sample DSLs
  (`37ab93b`).
- **2026-12-18** — Phase 3: classes, enums and exceptions (`bf65f18`), power
  assertions (`87aff60`). Phase 4 steps 1–3: object hooks (`39d1bee`),
  `metaClass` (`5b4d2e3`), categories (`03ad553`). History was rewritten and
  force-pushed this day to remove `Co-Authored-By: Claude` lines.
- **2026-12-17** — Phases 0–2: foundations, lexer and parser, runtime,
  sema, interpreter, regular expressions, collections, closures and REPL,
  their conformance cases, and a comparison with groovyrs (`05ec440` to
  `f9b174f`).
