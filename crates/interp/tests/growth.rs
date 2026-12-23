//! Checks that operations on one item do not take longer in a large
//! collection, as they would if they copied it. Every operation is timed on a
//! small and on a large collection of the same kind, one right after the
//! other, so that the speed of the machine does not matter.

use std::fmt::Write as _;
use std::io::{self, Write};
use std::thread;
use std::time::{Duration, Instant};

use rustgroovy_interp::{Options, run};
use rustgroovy_parser::parse;
use rustgroovy_sema::resolve;

const STACK: usize = 64 << 20;
const ROUNDS: usize = 3;
/// What a large collection may take in addition. Copying it a thousand times
/// takes much longer.
const TOLERANCE: Duration = Duration::from_millis(50);

/// How to make a collection `c` of `n` items, how many a large one has, and
/// operations that take constant time in Java.
const KINDS: &[(&str, usize, &[&str])] = &[
    (
        "(1..n).toList()",
        200_000,
        &[
            "c[i % 100]",
            "c[-1]",
            "c[0..1]",
            "c.get(i % 100)",
            "c.size()",
            "c.isEmpty()",
            "c ? 1 : 0",
            "c.first()",
            "c.last()",
            "c.head()",
            "c.getFirst()",
            "c.getLast()",
            "c.take(2)",
            "c.subList(0, 2)",
            "c.subList(0, 50)[1]",
            "c.iterator().next()",
            "c.find { true }",
            "c.any { true }",
            "c[0] = 1",
            "c.set(0, 1)",
            "c << 1",
            "c.add(1)",
            "c.removeLast()",
        ],
    ),
    (
        "(1..n)",
        200_000,
        &[
            "c[i % 100]",
            "c.get(i % 100)",
            "c.size()",
            "c.first()",
            "c.last()",
            "c.getFirst()",
            "c.getLast()",
            "c.contains(i)",
            "i in c",
            "c.find { true }",
            "c.any { true }",
        ],
    ),
    (
        "('a,' * n).split(',')",
        200_000,
        &[
            "c[i % 100]",
            "c.length",
            "c.size()",
            "c.first()",
            "c.last()",
            "c[0..1]",
            "c[0] = 'b'",
            "c.find { true }",
        ],
    ),
    (
        "(1..n).collectEntries { [it, it] }",
        50_000,
        &[
            "c[i % 100]",
            "c.get(i % 100)",
            "c.size()",
            "c.isEmpty()",
            "c ? 1 : 0",
            "c.containsKey(i)",
            "c.keySet().size()",
            "c.keySet().first()",
            "c.values().first()",
            "c.entrySet().first()",
            "c.find { true }",
            "c.any { true }",
            "c[1] = 1",
            "c.put(1, 1)",
        ],
    ),
    (
        "(1..n).toSet()",
        50_000,
        &[
            "c.contains(i)",
            "i in c",
            "c.size()",
            "c.first()",
            "c.take(2)",
            "c.iterator().next()",
            "c.find { true }",
            "c.any { true }",
            "c << 1",
        ],
    ),
    (
        "new LinkedHashSet((1..n).toList())",
        50_000,
        &["c.contains(i)", "c.first()", "c.find { true }", "c << 1"],
    ),
    (
        "new TreeMap((1..n).collectEntries { [it, it] })",
        50_000,
        &["c[i % 100]", "c.find { true }", "c[1] = 1"],
    ),
    (
        "'a' * n",
        8_000_000,
        &[
            "c[i % 100]",
            "c[-1]",
            "c[0..1]",
            "c.charAt(i % 100)",
            "c.length()",
            "c.size()",
            "c.isEmpty()",
            "c ? 1 : 0",
            "c.substring(1, 3)",
            "c.take(2)",
            "c.startsWith('a')",
        ],
    ),
    (
        "new StringBuilder('a' * n)",
        8_000_000,
        &[
            "c << 'b'",
            "c.append(i).append('b')",
            "c.length()",
            "c.isEmpty()",
            "c ? 1 : 0",
            "c.charAt(i % 100)",
        ],
    ),
];

/// Remembers when a script prints.
struct Clock(Vec<Instant>);

impl Write for Clock {
    fn write(&mut self, text: &[u8]) -> io::Result<usize> {
        self.0.push(Instant::now());
        Ok(text.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// When the script prints.
fn times(source: &str) -> Vec<Instant> {
    let options = Options {
        class: "test".into(),
        stack: STACK,
        always_collect: false,
        args: Vec::new(),
    };
    thread::scope(|scope| {
        let run = || {
            let program = parse(source).and_then(|script| resolve(&script, "test"));
            let program = program.unwrap_or_else(|e| panic!("{source}: {e:?}"));
            let mut clock = Clock(Vec::new());
            let result = run(&program, &options, &mut clock);
            assert_eq!(result, Ok(()), "{source}");
            clock.0
        };
        let thread = thread::Builder::new().stack_size(STACK + (32 << 20));
        let thread = thread.spawn_scoped(scope, run).expect("a thread");
        thread.join().expect("no panic")
    })
}

#[test]
fn one_item_takes_as_long_in_a_large_collection() {
    let mut slow = String::new();
    for (new, large, operations) in KINDS {
        let mut source = format!("def make(int n) {{ {new} }}\ndef x\n");
        writeln!(source, "def both = [make(100), make({large})]").unwrap();
        for operation in *operations {
            writeln!(
                source,
                "for (r in 1..{ROUNDS}) for (c in both) {{
                    print 1
                    for (int i = 0; i < 1000; i++) {{ x = {operation} }}
                    print 1
                }}"
            )
            .unwrap();
        }
        let times = times(&source);
        for (operation, times) in operations.iter().zip(times.chunks(4 * ROUNDS)) {
            let fastest = |at: usize| {
                let rounds = times.chunks(4).map(|round| round[at + 1] - round[at]);
                rounds.min().expect("a round")
            };
            let (small, large) = (fastest(0), fastest(2));
            if large > small * 5 + TOLERANCE {
                writeln!(slow, "{new}: {operation}: {small:?}, large: {large:?}").unwrap();
            }
        }
    }
    assert!(slow.is_empty(), "these depend on the size:\n{slow}");
}
