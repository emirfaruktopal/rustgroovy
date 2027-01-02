//! Runs scripts in this process, each also with the collector running as often
//! as possible. What Apache Groovy prints is compared in `tests/conformance`.

use std::io::{self, Write};
use std::thread;

use rustgroovy_diagnostics::{Diagnostic, Kind};
use rustgroovy_interp::{Options, run};
use rustgroovy_parser::parse;
use rustgroovy_sema::resolve;

const STACK: usize = 64 << 20;

fn run_once(source: &str, always_collect: bool) -> (String, Result<(), Diagnostic>) {
    let options = Options {
        class: "test".into(),
        stack: if always_collect { STACK / 64 } else { STACK },
        always_collect,
        args: Vec::new(),
    };
    thread::scope(|scope| {
        let run = || {
            let program = parse(source).and_then(|script| resolve(&script, "test"));
            let program = program.unwrap_or_else(|e| panic!("{source}: {e:?}"));
            let mut out = Vec::new();
            let result = run(&program, &options, &mut out);
            (String::from_utf8(out).expect("UTF-8"), result)
        };
        let thread = thread::Builder::new().stack_size(STACK + (32 << 20));
        let thread = thread.spawn_scoped(scope, run).expect("a thread");
        thread.join().expect("no panic")
    })
}

fn run_script(source: &str) -> (String, Result<(), Diagnostic>) {
    let result = run_once(source, false);
    assert_eq!(result, run_once(source, true), "{source}");
    result
}

fn output(source: &str) -> String {
    let (output, result) = run_script(source);
    assert_eq!(result, Ok(()), "{source}");
    output.replace("\r\n", "\n")
}

/// Runs a script that fails at the text `at` and returns the exception.
fn exception(source: &str, at: &str) -> (String, Option<String>) {
    let diagnostic = run_script(source).1.expect_err(source);
    let span = diagnostic.span();
    assert_eq!(
        &source[span.start as usize..span.end as usize],
        at,
        "{source}"
    );
    match diagnostic.kind() {
        Kind::Exception { class, message } => (class.clone(), message.clone()),
        kind => panic!("{source}: {kind:?}"),
    }
}

#[test]
fn values_survive_collections_while_they_are_needed() {
    let source = "
        def wrap(x) { def garbage = 'g' * 10; \"<${x}>\" }
        def join(a, b) { a + b }
        println join(wrap('a' + 1), wrap('b' + 2)) + wrap(wrap(1G + 2G))
        def s = ''
        for (i in 1..5) s += wrap(i) + (1.5 + i)
        println s
        println(wrap(1) == wrap(1) ? wrap('yes') : wrap('no'))
    ";
    let expected = "<a1><b2><<3>>\n<1>2.5<2>3.5<3>4.5<4>5.5<5>6.5\n<yes>\n";
    assert_eq!(output(source), expected);
}

#[test]
fn memory_is_reused_in_long_loops() {
    let source = "
        def s = ''
        for (int i = 0; i < 3000; i++) { s = 'x' * 1000 + i }
        println s.length()
    ";
    assert_eq!(output(source), "1004\n");
}

#[test]
fn operands_are_evaluated_from_left_to_right() {
    let source = "
        def f(x) { print x; x }
        println f(1) + f(2) * f(3)
        println f(0) && f(1) || f(2)
        x = 1
        println x + (x = 5) + x
    ";
    assert_eq!(output(source), "1237\n02true\n11\n");
}

#[test]
fn exceptions_point_to_the_code() {
    let cases = [
        (
            "println 1; println 1 / 0",
            "1 / 0",
            "java.lang.ArithmeticException",
        ),
        (
            "def x = null; x.foo()",
            "x.foo()",
            "java.lang.NullPointerException",
        ),
        (
            "println nothing",
            "nothing",
            "groovy.lang.MissingPropertyException",
        ),
        ("f(1, 2)", "f(1, 2)", "groovy.lang.MissingMethodException"),
        (
            "def f(int x) { x }; f('a')",
            "f('a')",
            "groovy.lang.MissingMethodException",
        ),
    ];
    for (source, at, class) in cases {
        assert_eq!(exception(source, at).0, class, "{source}");
    }
}

#[test]
fn endless_recursion_is_an_exception() {
    let (class, message) = exception("def f() { f() }\nf()", "f()");
    assert_eq!(class, "java.lang.StackOverflowError");
    assert_eq!(message, None);
}

#[test]
fn output_before_an_exception_is_kept() {
    let (output, result) = run_script("print 'a'; print 'b'; 1 / 0");
    assert_eq!(output, "ab");
    assert!(result.is_err());
}

#[test]
fn unsupported_behavior_stops_the_script() {
    let cases = [
        "print 1; assert 1e3 == 2 : 'message'",
        "print 1; println 'abc'.getBytes('UTF-16')",
        "print 1; def f(a) { 1 }; def f(int a) { 2 }; f((Object) 1)",
        "print 1; String.format('%-d', 5)",
        "print 1; printf('%tY', 0)",
        "print 1; [1].multiply(2147483647)",
        "print 1; [1, 2, 3] * 715827882",
        "print 1; 'a' * 2147483647",
        "print 1; 'ab'.padLeft(2147483647)",
        "print 1; 'ab'.padRight(600000000)",
        "print 1; 'ab'.center(600000000, '*')",
        "print 1; new int[2147483647]",
    ];
    for source in cases {
        let (output, result) = run_script(source);
        assert_eq!(output, "1", "{source}");
        let kind = result.expect_err(source).kind().clone();
        assert!(
            matches!(kind, Kind::Unsupported { .. }),
            "{source}: {kind:?}"
        );
    }
}

/// Java ignores it when nothing reads the output anymore.
#[test]
fn closed_output_is_ignored() {
    struct Closed;

    impl Write for Closed {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
    }

    let program = resolve(&parse("println 1; println 2").unwrap(), "test").unwrap();
    let options = Options {
        class: "test".into(),
        stack: 1 << 20,
        always_collect: false,
        args: Vec::new(),
    };
    assert_eq!(run(&program, &options, &mut Closed), Ok(()));
}
