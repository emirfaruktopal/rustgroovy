# Roadmap

A phase is done when its exit criterion holds, not on a date.

| Phase | Scope | Done when |
|---|---|---|
| 0 (done) | Workspace, CI, diagnostics, conformance runner | Cases are recorded from Apache Groovy and compared |
| 1 (done) | Types, operators, conditions, loops, functions, strings, basic GStrings, garbage collector; running files, `-e`, `check` | Core cases pass, also when collecting at every safepoint |
| 2 | Lists, maps, ranges, closures, lazy GStrings, regular expressions, common GDK methods, REPL | Closure cases pass, including delegates and captures |
| 3 | Classes, inheritance, multiple dispatch, properties, enums, exceptions, power assertions | Object model cases pass |
| 4 | `methodMissing`, `ExpandoMetaClass`, categories, traits, `@Canonical`, `@Immutable` | Sample DSLs run |
| 5 | JSON, files, dates, formatting | A set of real scripts runs |
| 6 | Profiling, then bytecode and a VM if justified | A prototype is at least 1.5 times faster, otherwise it is dropped |
| 7 | Optional JVM bridge | A real Java library can be called |

**Checkpoint after phase 2:** compare honestly with groovyrs. Without a real
advantage, narrow the goal.

Since phase 1, every case must pass unless `tests/conformance/pending.txt` lists
it, so that a case cannot fall back from "pass" to "unsupported" unnoticed.

## Not planned

- Running Gradle, Jenkins, Spock or Grails
- Producing `.class` files
- A JIT compiler
