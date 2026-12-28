# Roadmap

A phase is done when its exit criterion holds, not on a date.

| Phase | Scope | Done when |
|---|---|---|
| 0 (done) | Workspace, CI, diagnostics, conformance runner | Cases are recorded from Apache Groovy and compared |
| 1 (done) | Types, operators, conditions, loops, functions, strings, basic GStrings, garbage collector; running files, `-e`, `check` | Core cases pass, also when collecting at every safepoint |
| 2 (done) | Lists, maps, ranges, closures, lazy GStrings, regular expressions, common GDK methods, REPL | Closure cases pass, including delegates and captures |
| 3 (done) | Classes, inheritance, multiple dispatch, properties, enums, exceptions, power assertions | Object model cases pass |
| 4 (done) | `methodMissing`, `ExpandoMetaClass`, categories, traits, `@Canonical`, `@Immutable` | Sample DSLs run |
| 5 (done) | JSON, files, dates, formatting | A set of real scripts runs (`tests/conformance/scripts`) |
| 6 (done) | Profiling, then bytecode, which a prototype justified ([decision 7](adr/0007-register-bytecode.md)) | All code runs as bytecode with unchanged results, and the tree walker is gone |
| 7 (done) | Optional JVM bridge, with the JVM in its own process ([decision 8](adr/0008-jvm-in-its-own-process.md)) | A real Java library can be called |

## Checkpoint after phase 2

The plan was to compare honestly with groovyrs here, and to narrow the goal if
there is no real advantage. Its code and its list of known gaps were read at
commit 728e5db of 2026-12-09; it was not run.

- **groovyrs covered far more.** It had classes, exceptions, traits, enums, JSON,
  XML, dates and editor support, none of which existed here after phase 2. Of these, only
  XML and editor support are still missing.
- **This project follows Apache Groovy more closely in what it has.** A delegate
  with any `resolveStrategy` works, `keySet()`, `values()` and `entrySet()` are
  live views, the garbage collector frees memory while a script runs, and
  regular expressions know atomic groups and `\G`. groovyrs lists the first two
  as gaps, keeps all objects until the script ends, and refuses those patterns.
- **Both** check themselves against Apache Groovy with recorded results and
  random programs.

So the advantage was fidelity, not coverage. The goal stayed the same, and phase 3
had to show whether that is enough, because few real scripts run without classes and
exceptions.

Since phase 1, every case must pass unless `tests/conformance/pending.txt` lists
it, so that a case cannot fall back from "pass" to "unsupported" unnoticed.

## Not planned

- Running Gradle, Jenkins, Spock or Grails
- Producing `.class` files
- A JIT compiler
