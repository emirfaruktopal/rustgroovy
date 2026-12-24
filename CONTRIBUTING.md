# Contributing

## Before sending a change

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo conformance check
cargo conformance check --always-collect
```

The cases in `tests/conformance/jvm` and two tests of the command line need Java 17
or later.

## Rules

- **Never give a silently wrong result.** If something is not implemented,
  report `Diagnostic::unsupported`. A conformance mismatch blocks a merge; an
  unsupported case does not.
- **Ask Apache Groovy, not memory.** Behavior changes come with a conformance
  case.
- **No unsafe code.** The workspace forbids it. An exception needs its own
  design decision in `docs/adr`.
- **New dependencies need a reason** and a license compatible with Apache-2.0,
  and a line in `THIRD-PARTY-LICENSES.md`.
- Contributions are under both the MIT License and the Apache License 2.0.
- Code or tests adapted from Apache Groovy must keep their license header and
  be listed in `NOTICE`.

## Speed

`cargo speed` times the scripts in `crates/cli/benches/speed`. Give it the
absolute path of another build to compare both. Compare on one machine only.

`crates/bench` has benchmarks for [CodSpeed](https://codspeed.io), which runs
them in CI on every pull request and reports changes against `main`. They time
the interpreter on the scripts of `cargo speed` and on the examples in
`tests/conformance/scripts`, and the parser and the resolver on the examples.
CodSpeed counts the work of the CPU in a simulation, so the results do not depend
on the machine. To run them locally:

```sh
cargo bench -p rustgroovy-bench                 # Times them on this machine
cargo install --locked cargo-codspeed           # Or, with the CodSpeed CLI:
cargo codspeed build -m simulation -p rustgroovy-bench
codspeed run -m simulation -- cargo codspeed run -p rustgroovy-bench
```

`crates/interp/tests/growth.rs` runs with the other tests. It fails if an
operation on one item takes longer in a large collection. Add operations there
that take constant time in Java.

## Changing the Java half of the bridge

`crates/jvm/java/Bridge.class` is embedded in the program, so that building needs
no Java. After a change of `Bridge.java`, compile it with Java 17, because other
versions give other bytes and CI compares them:

```sh
javac -g:none --release 17 crates/jvm/java/Bridge.java
```

It has to stay a single class without nested or anonymous ones.

## Adding a conformance case

This needs Apache Groovy 6.0.1 on a current JDK. Set `GROOVY` if it is not on
the `PATH`.

1. Add `tests/conformance/<area>/<name>.groovy`, using only `a-z`, `0-9` and
   `_` in the name. Print what you want to compare.
2. Run `cargo conformance record`.
3. If the case needs a feature that does not exist yet, add it to
   `tests/conformance/pending.txt`. All other cases must pass.
4. Read the new `.expected.json` and check that it shows what you meant to
   test, then commit both files.

Scripts must give the same output every time, and must not call `System.exit`,
because all cases share one JVM while recording.

## Releases

1. Set the version in `Cargo.toml`, also of the ten parts under
   `[workspace.dependencies]`, run `cargo check` for `Cargo.lock`, and give
   the version a heading `## x.y.z` in `CHANGELOG.md`.
2. Run the workflow `Release` by hand to build and test the programs without a
   release.
3. Push the tag `vx.y.z`. The workflow makes a draft release with the programs.
4. Try the files, then publish the draft on GitHub.
5. Publish the crates with `cargo publish --workspace`, after `--dry-run`. A
   published version cannot be replaced, only yanked. Deleting a whole crate is possible
   only under the conditions in https://crates.io/policies.
