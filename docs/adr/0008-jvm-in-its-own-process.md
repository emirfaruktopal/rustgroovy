# 8. Reach Java libraries through a JVM in its own process

**Context.** Phase 7 is an optional bridge to Java libraries. The architecture
had foreseen loading a JVM through JNI. That needs unsafe code, which the
workspace forbids, and a crash in Java code would take the script with it. The
other way is a second process that runs a small Java program and answers
requests over a pipe. A prototype of it was measured on 2026-12-23 on one Linux
machine with `commons-codec` 1.23.0. Medians of 7 runs with Java 17, 21 and 27:

| | Limit | Measured |
|---|---|---|
| Start of the JVM to the first result of the library | 100 ms | 36 to 47 ms |
| Call of a static method with two numbers | 20 µs | 3.6 to 3.9 µs |
| Call with a string, SHA-256 included | 20 µs | 5.6 to 6.8 µs |
| New object, a call on it, and its release | 20 µs | 7.9 to 8.6 µs |
| Java method that calls a closure back | 20 µs | 6.9 to 7.5 µs |

One start of the 42 took 112 ms. With JNI, a C program had a JVM ready after
about 12 ms, and a call took 0.07 µs. Apache Groovy needs about 0.73 s for a
script that makes the same library call.

**Decision.** Use a process of its own, with the standard library of Rust and no
new dependency. The Java program is kept as source, and its compiled classes are
embedded in `rustgroovy`. The JVM starts only for scripts that use a Java class
through the bridge; all others keep running without Java. Values with an exact
counterpart are copied, all other Java objects stay in the JVM and are referred
to by a number. Which method a call means is decided here, by the rules in
`runtime`, from signatures that the JVM lists once per class.

**Consequences.** A million calls take several seconds, so the bridge suits
libraries that do much work per call. Both sides wait for each other, so a
closure can call Java again; the prototype nested that 200 deep. A closure that
Java calls from another thread fails, as the interpreter is
[single-threaded](0005-single-threaded.md). `System.out` goes through the pipe to
keep the order of the output, and reading `System.in` fails in Java code. If the JVM
ends, the script gets an error. Objects that hold each other across both heaps
are not freed before the end of the script. `@Grab` and script classes that
extend Java classes stay unsupported.

The prototype left open how lists and maps behave when both sides change them.
Since step 3, both sides have a copy and pass on the changes with each call. The
alternative, to leave them in the JVM, would have needed a second version of every
library method, and a call for every item. The price is that a call takes longer
with large collections: the JVM compares all of those that the script still uses.
