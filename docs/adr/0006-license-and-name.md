# 6. License and name

**Context.** Apache Groovy uses the Apache License 2.0, and we may adapt tests
or code from it. The [ASF trademark policy](https://www.apache.org/foundation/marks/)
generally does not allow its marks in the names of other software products.

**Decision.** Use the Apache License 2.0. Treat `rustgroovy` as a working title
and choose an independent name before any release. Until then `publish = false`
prevents publishing crates by accident.

**Consequences.** Adapted files keep their headers and are listed in `NOTICE`.
Renaming touches the crate names, the binary and the documentation.
