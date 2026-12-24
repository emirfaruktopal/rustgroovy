# 6. License and name

**Context.** Apache Groovy uses the Apache License 2.0, and we may adapt tests
or code from it. The [ASF trademark policy](https://www.apache.org/foundation/marks/)
generally does not allow its marks in the names of other software products.

**Decision.** Use the Apache License 2.0. Treat `rustgroovy` as a working title
and choose an independent name before any release. Until then `publish = false`
prevents publishing crates by accident.

**Update, 2026-12-23.** The maintainer decided to keep the name `rustgroovy` for
the first release, knowing that the policy above may require a new name later.
The README says at the top that the project is independent. `publish = false`
stays until a separate decision about crates.io, where a published name cannot
be changed.

**Update, 2026-12-23.** `README.md` and `docs/` are under CC-BY-4.0. The source code is under the MIT License or the
Apache License 2.0, except for the files in `NOTICE`: they are translated from Apache
Groovy or follow OpenJDK, and stay under the Apache License 2.0 only. So does the
program as a whole, and `license` in `Cargo.toml`.

**Update, 2026-12-24.** The maintainer decided to publish on crates.io under the name
`rustgroovy`, although the policy above may still require a new name. A crate cannot be
renamed there. Its owner can delete it within 72 hours, later only while it has a single
owner, few downloads and no crate that depends on it (https://crates.io/policies).
The program is the crate `rustgroovy`, before `rustgroovy-cli`. crates.io takes no dependencies by path, so the ten libraries are published as `rustgroovy-*` too.
They are internal parts without a stable interface and require each other in the exact same
version. `rustgroovy-conformance` keeps `publish = false`.

**Consequences.** Adapted files keep their headers and are listed in `NOTICE`.
Renaming touches the crate names, the binary and the documentation.
