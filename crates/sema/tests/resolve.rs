//! Checks which programs are refused and where.

use rustgroovy_diagnostics::{Diagnostic, Kind};
use rustgroovy_parser::parse;
use rustgroovy_sema::hir::{Expr, ExprKind, Program, Stmt};
use rustgroovy_sema::resolve;

fn program(source: &str) -> Program {
    resolve(&parse(source).expect(source), "test").unwrap_or_else(|e| panic!("{source}: {e:?}"))
}

fn refused(source: &str) -> Diagnostic {
    let Err(diagnostic) = resolve(&parse(source).expect(source), "test") else {
        panic!("accepted: {source}");
    };
    diagnostic
}

/// Checks that Groovy would refuse the program too, at the text `at`.
fn assert_invalid(source: &str, at: &str) {
    let diagnostic = refused(source);
    assert!(
        matches!(diagnostic.kind(), Kind::Invalid),
        "{source}: {diagnostic:?}"
    );
    let span = diagnostic.span();
    assert_eq!(
        &source[span.start as usize..span.end as usize],
        at,
        "{source}"
    );
}

fn assert_unsupported(source: &str) {
    let diagnostic = refused(source);
    assert!(
        matches!(diagnostic.kind(), Kind::Unsupported { .. }),
        "{source}: {diagnostic:?}"
    );
}

#[test]
fn names_are_unique_in_nested_scopes() {
    assert_invalid("def x = 1; if (x) { def x = 2 }", "x");
    assert_invalid("def f(a, a) { }", "a");
    assert_invalid("for (i in 1..2) { for (i in 1..2) { } }", "i");
    program("if (1) { def x = 1 } else { def x = 2 }");
    program("def x = 1; def f() { def x = 2 }");
}

#[test]
fn slots_are_reused() {
    let program = program("if (1) { def a; def b } else { def c }\ndef d");
    assert_eq!(program.main.slots, 2);
}

#[test]
fn methods_do_not_see_local_variables() {
    let mut program = program("def local = 1; global = 2; def f() { local + global }");
    program.globals.sort();
    assert_eq!(program.globals, ["global", "local"]);
}

#[test]
fn jumps_need_a_target() {
    assert_invalid("break", "break");
    assert_invalid("switch (1) { case 1: continue }", "continue");
    assert_invalid("a: while (1) { break b }", "break b");
    program("a: while (1) { while (1) { continue a } }");
    program("switch (1) { case 1: break }");
}

#[test]
fn methods_have_different_signatures() {
    let diagnostic = refused("def f(a) { }\ndef f(b) { }");
    assert!(matches!(diagnostic.kind(), Kind::Invalid));
    let diagnostic = refused("def f(a, b = 1) { }\ndef f(a) { }");
    assert!(matches!(diagnostic.kind(), Kind::Invalid));
    program("def f(int a) { }\ndef f(String a) { }");
}

#[test]
fn void_methods_return_nothing() {
    assert_invalid("void f() { return 1 }", "1");
    program("void f() { return }");
    program("void f() { return null }");
}

#[test]
fn final_variables_keep_their_value() {
    assert_invalid("final x = 1; x = 2", "x");
    assert_invalid("final x = 1; x++", "x");
    assert_invalid("def f(final x) { x += 1 }", "x");
}

#[test]
fn imports_are_checked() {
    for source in [
        "import java.awt.*",
        "import foo.Bar",
        "import java.util.concurrent.TimeUnit",
        "import groovy.transform.Canonical as C",
        "import java.util.regex.Pattern as X\nimport java.util.regex.Matcher as X",
    ] {
        assert_unsupported(source);
    }
    assert_invalid(
        "import java.util.regex.Pattern\nclass Pattern { }",
        "Pattern",
    );
}

#[test]
fn annotations_of_classes_are_checked() {
    assert_invalid("@Canonical class A { }", "Canonical");
    for source in [
        "import groovy.transform.*\n@ToString(cache = true) class A { }",
        "import groovy.transform.*\n@Canonical @Immutable class A { }",
        "import groovy.transform.*\n@EqualsAndHashCode(cache = true) class A { }",
        "import groovy.transform.*\n@EqualsAndHashCode enum E { X }",
        "import groovy.transform.*\n@EqualsAndHashCode(includeFields = true) class A { private A a }",
        "import groovy.transform.*\n@TupleConstructor(pre = { }) class A { }",
        "import groovy.transform.*\n@TupleConstructor @Immutable class A { int a }",
        "import groovy.transform.*\n@TupleConstructor(force = true) class A { int a; A(int b) { } }",
        "import groovy.transform.*\nclass B { def b }\n@TupleConstructor(includeSuperProperties = true) class A extends B { }",
        "import groovy.transform.Canonical\n@Canonical enum E { X }",
        "import groovy.transform.Canonical\ntrait T { }\n@Canonical class A implements T { }",
        "import groovy.transform.Canonical\n@Canonical class A extends Exception { def a }",
        "import groovy.transform.Immutable\n@Immutable class A { Set a }",
        "import groovy.transform.Immutable\n@Immutable class A { def a }",
        "import groovy.transform.Immutable\n@Immutable class A { String a = 'x' }",
        "import groovy.transform.Immutable\n@Immutable class A { private int a }",
        "import groovy.transform.Immutable\nclass B { }\n@Immutable class A extends B { }",
    ] {
        assert_unsupported(source);
    }
}

#[test]
fn static_code_is_refused_where_types_decide() {
    let start = "import groovy.transform.*\n@CompileStatic class A { def f(a) { a } }\n";
    let both = "def g(Object a) { 1 }\ndef g(String a) { 2 }";
    program(both);
    assert_unsupported(&format!("{start}{both}"));
    program(&format!("{start}def g(a) {{ 1 }}\ndef g(a, b) {{ 2 }}"));
    assert_unsupported(&format!("{start}def x = 1\nprintln(x ? [x].size() : 1.5d)"));
    assert_unsupported("record P(int x) { def f(b) { b ? x + 1 : 1.5d } }");
    program("record P(int x) { def f(b) { b ? 'a' : 'b' } }");
    assert_invalid("@CompileStatic def f() { }", "CompileStatic");
}

#[test]
fn records_and_static_imports_are_checked() {
    assert_invalid("record P(int x) { int y }", "y");
    assert_unsupported("record P(int size) { }");
    assert_unsupported("record P(int x) { def getX() { 1 } }");
    assert_unsupported("import static foo.Bar.baz");
    assert_unsupported("class U { static n = 1 }\nimport static U.n\nn++");
    let twice = "import static java.lang.Math.max\nimport static java.lang.Integer.max";
    assert_invalid(twice, "import static java.lang.Integer.max");
}

#[test]
fn uncertain_programs_are_unsupported() {
    for source in [
        "println(1 + (Object) 2)",
        "'abc'.indexOf((Object) 'b')",
        "println binding",
        "def getCount() { 1 }; println count",
        "def invokeMethod(String name, args) { }",
        "println Thread",
        "println test",
    ] {
        assert_unsupported(source);
    }
    assert_invalid("test = 1", "test");
}

#[test]
fn the_last_value_is_returned() {
    let returns = |source: &str| {
        let program = program(source);
        matches!(
            program.functions[0].body.statements.last(),
            Some(Stmt::Return(Some(_)))
        )
    };
    assert!(returns("def f() { 1 }"));
    assert!(!returns("void f() { println() }"));
    assert!(!returns("def f() { while (true) { } }"));
    let nested = program("def f(x) { if (x) { 1 } else { 2 } }");
    let Some(Stmt::If {
        then, otherwise, ..
    }) = nested.functions[0].body.statements.last()
    else {
        panic!("not an if");
    };
    assert!(matches!(then[..], [Stmt::Return(_)]));
    assert!(matches!(otherwise[..], [Stmt::Return(_)]));
}

#[test]
fn conditional_results_get_a_common_type() {
    let widened = |source: &str| {
        let program = program(source);
        let Some(Stmt::Expr(Expr {
            kind: ExprKind::Ternary(_, then, otherwise),
            ..
        })) = program.main.statements.last()
        else {
            panic!("not a conditional expression");
        };
        [then, otherwise].map(|expr| matches!(expr.kind, ExprKind::Widen(..)))
    };
    assert_eq!(widened("true ? 1 : 2L"), [true, false]);
    assert_eq!(widened("true ? 1.5d : 2"), [false, true]);
    assert_eq!(widened("true ? 1 : 2"), [false, false]);
    assert_eq!(widened("true ? 1 : 2.5"), [false, false]);
    assert_eq!(widened("def x = 1; true ? x : 2L"), [false, false]);
    assert_eq!(
        widened("Integer x = 1; Long y = 2; true ? x : y"),
        [false, false]
    );
}
