//! Checks the shape of the syntax tree with a compact notation: operators and
//! calls are written in prefix form with parentheses.

use rustgroovy_ast::{Access, Closure, Expr, ExprKind, Literal, MapEntry, Stmt, StmtKind};
use rustgroovy_diagnostics::Kind;
use rustgroovy_parser::parse;

fn dot(access: Access) -> &'static str {
    match access {
        Access::Plain => ".",
        Access::Safe => "?.",
        Access::Spread => "*.",
    }
}

fn list(exprs: &[Expr]) -> String {
    exprs.iter().map(expr).collect::<Vec<_>>().join(", ")
}

fn closure(closure: &Closure) -> String {
    let params = closure.params.as_ref().map_or("it".into(), |params| {
        let names: Vec<_> = params.iter().map(|param| param.name.as_str()).collect();
        names.join(", ")
    });
    let body: Vec<_> = closure
        .body
        .iter()
        .map(|statement| match &statement.kind {
            StmtKind::Expr(value) => expr(value),
            _ => "...".into(),
        })
        .collect();
    format!("{{{params} -> {}}}", body.join("; "))
}

fn expr(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Literal(literal) => match literal {
            Literal::Null => "null".into(),
            Literal::Boolean(b) => b.to_string(),
            Literal::Integer(n) => n.to_string(),
            Literal::Long(n) => format!("{n}L"),
            Literal::BigInteger(n) => format!("{n}G"),
            Literal::BigDecimal(n) => n.clone(),
            Literal::Float(n) => format!("{n}f"),
            Literal::Double(n) => format!("{n}d"),
            Literal::String(s) => format!("{s:?}"),
        },
        ExprKind::GString { texts, values } => {
            let mut out = format!("(gstring {:?}", texts[0]);
            for (value, text) in values.iter().zip(&texts[1..]) {
                out += &format!(" {} {text:?}", expr(value));
            }
            out + ")"
        }
        ExprKind::Name(name) => name.clone(),
        ExprKind::Property {
            object,
            name,
            access,
        } => format!("{}{}{name}", expr(object), dot(*access)),
        ExprKind::Index {
            object,
            index,
            safe,
        } => {
            let safe = if *safe { "?" } else { "" };
            format!("(at{safe} {} {})", expr(object), expr(index))
        }
        ExprKind::CallValue { callee, args } => format!("({})({})", expr(callee), list(args)),
        ExprKind::Computed {
            target, name, args, ..
        } => format!(
            "{}.({}){}",
            target.as_deref().map(expr).unwrap_or_default(),
            expr(name),
            args.as_deref()
                .map(|args| format!("({})", list(args)))
                .unwrap_or_default()
        ),
        ExprKind::MethodPointer(object, name) => format!("{}.&{name}", expr(object)),
        ExprKind::List(items) => format!("[{}]", list(items)),
        ExprKind::Map(entries) => {
            let entries = entries.iter().map(|entry| match entry {
                MapEntry::Pair(key, value) => format!("{}: {}", expr(key), expr(value)),
                MapEntry::Spread(map) => format!("*: {}", expr(map)),
            });
            format!("[{}]", entries.collect::<Vec<_>>().join(", "))
        }
        ExprKind::Spread(value) => format!("*{}", expr(value)),
        ExprKind::Closure(code) => closure(code),
        ExprKind::This => "this".into(),
        ExprKind::Call {
            target,
            name,
            args,
            access,
        } => {
            let target = target.as_ref();
            let target = target.map_or(String::new(), |t| expr(t) + dot(*access));
            format!("{target}{name}({})", list(args))
        }
        ExprKind::Unary(op, value) => format!("({op:?} {})", expr(value)),
        ExprKind::Binary(op, a, b) => format!("({op:?} {} {})", expr(a), expr(b)),
        ExprKind::And(a, b) => format!("(And {} {})", expr(a), expr(b)),
        ExprKind::Or(a, b) => format!("(Or {} {})", expr(a), expr(b)),
        ExprKind::Ternary(a, b, c) => format!("(if {} {} {})", expr(a), expr(b), expr(c)),
        ExprKind::Elvis(a, b) => format!("(?: {} {})", expr(a), expr(b)),
        ExprKind::ElvisAssign(a, b) => format!("(?= {} {})", expr(a), expr(b)),
        ExprKind::Assign { op, target, value } => match op {
            Some(op) => format!("({op:?}= {} {})", expr(target), expr(value)),
            None => format!("(= {} {})", expr(target), expr(value)),
        },
        ExprKind::Step {
            prefix,
            increment,
            target,
        } => {
            let sign = if *increment { "++" } else { "--" };
            if *prefix {
                format!("({sign}_ {})", expr(target))
            } else {
                format!("(_{sign} {})", expr(target))
            }
        }
        ExprKind::Cast(ty, value) => format!("(cast {} {})", ty.name, expr(value)),
        ExprKind::As(value, ty) => format!("(as {} {})", expr(value), ty.name),
        ExprKind::InstanceOf { value, ty, negated } => {
            let not = if *negated { "!" } else { "" };
            format!("({not}instanceof {} {})", expr(value), ty.name)
        }
        ExprKind::Range { from, to, .. } => format!("(range {} {})", expr(from), expr(to)),
        ExprKind::Switch { subject, cases } => {
            format!("(switch {} {})", expr(subject), cases.len())
        }
        ExprKind::JavaEquals(..) => unreachable!("only sema creates these"),
        ExprKind::ImmutableCopy(value) => format!("(immutable {})", expr(value)),
        ExprKind::Super => "super".into(),
        ExprKind::OuterThis(ty) => format!("{}.this", ty.name),
        ExprKind::Attribute {
            object,
            name,
            access,
        } => format!("{}{}@{name}", expr(object), dot(*access)),
        ExprKind::New { ty, args, body } => {
            let body = if body.is_some() { " {...}" } else { "" };
            format!("(new {}({}){body})", ty.name, list(args))
        }
        ExprKind::NewArray { ty, sizes } => format!("(new {} {})", ty.name, list(sizes)),
        ExprKind::CallConstructor { is_super, args } => {
            let callee = if *is_super { "super" } else { "this" };
            format!("{callee}({})", list(args))
        }
    }
}

/// Parses a single expression statement.
fn one(source: &str) -> String {
    let script = parse(source).unwrap_or_else(|e| panic!("{source}: {e:?}"));
    match &script.statements[..] {
        [
            Stmt {
                kind: StmtKind::Expr(e),
                ..
            },
        ] => expr(e),
        other => panic!("{source}: {other:?}"),
    }
}

/// The number of statements and functions.
fn counts(source: &str) -> (usize, usize) {
    let script = parse(source).unwrap_or_else(|e| panic!("{source}: {e:?}"));
    (script.statements.len(), script.functions.len())
}

#[track_caller]
fn invalid(source: &str) {
    let error = parse(source).expect_err(source);
    assert_eq!(*error.kind(), Kind::Invalid, "{source}: {error:?}");
}

#[track_caller]
fn unsupported(source: &str) {
    let error = parse(source).expect_err(source);
    assert!(
        matches!(error.kind(), Kind::Unsupported { .. }),
        "{source}: {error:?}"
    );
}

#[test]
fn arrays() {
    assert_eq!(one("new int[3]"), "(new int[] 3)");
    assert_eq!(one("new int[2][n + 1][]"), "(new int[][][] 2, (Add n 1))");
    assert_eq!(one("new int[2].length"), one("(new int[2]).length"));
    assert_eq!(one("new int[]{1, 2}"), one("(int[]) [1, 2]"));
    assert_eq!(one("new int[][]{{1}, {}}"), one("(int[][]) [[1], []]"));
    assert_eq!(one("x as String[]"), one("x as String[ ]"));
    assert_eq!(one("a[0][1]"), one("(a[0])[1]"));
    invalid("new int[]");
    invalid("new int[");
    unsupported("new int[]{{1}}");
}

#[test]
fn precedence() {
    assert_eq!(one("1 + 2 * 3"), "(Add 1 (Multiply 2 3))");
    assert_eq!(one("1 - 2 - 3"), "(Subtract (Subtract 1 2) 3)");
    assert_eq!(one("-2 ** 2"), "(Minus (Power 2 2))");
    assert_eq!(one("2 ** -1 * 3"), "(Multiply (Power 2 -1) 3)");
    assert_eq!(one("2 ** 3 ** 2"), "(Power (Power 2 3) 2)");
    assert_eq!(one("!a == b"), "(Equal (Not a) b)");
    assert_eq!(one("a || b && c"), "(Or a (And b c))");
    assert_eq!(one("a & b == c"), "(BitAnd a (Equal b c))");
    assert_eq!(one("a ? b : c ? d : e"), "(if a b (if c d e))");
    assert_eq!(one("a ?: b ?: c"), "(?: a (?: b c))");
    assert_eq!(one("a = b += c"), "(= a (Add= b c))");
    assert_eq!(one("a >> b > c"), "(Greater (ShiftRight a b) c)");
    assert_eq!(one("a >>> b"), "(ShiftRightUnsigned a b)");
    assert_eq!(one("1 + 1..n * 2"), "(range (Add 1 1) (Multiply n 2))");
    assert_eq!(one("a !in b"), "(NotIn a b)");
    assert_eq!(one("a !instanceof B"), "(!instanceof a B)");
}

#[test]
fn casts() {
    assert_eq!(one("(int) a + b"), "(Add (cast int a) b)");
    assert_eq!(one("(int) a.b()"), "(cast int a.b())");
    assert_eq!(one("(Integer) -1"), "(cast Integer -1)");
    assert_eq!(one("(a) - 1"), "(Subtract a 1)");
    assert_eq!(one("(A) + 1"), "(cast A (Plus 1))");
    assert_eq!(one("(A).b"), "A.b");
}

#[test]
fn negative_literals() {
    assert_eq!(one("-2147483648"), "-2147483648");
    assert_eq!(one("2147483648"), "2147483648L");
    assert_eq!(one("-9223372036854775808"), "-9223372036854775808L");
    assert_eq!(one("9223372036854775808"), "9223372036854775808G");
    assert_eq!(one("-5.abs()"), "(Minus 5.abs())");
    assert_eq!(one("0xFFFFFFFF"), "4294967295L");
    assert_eq!(one("0xFFFFFFFFi"), "-1");
    assert_eq!(one("0xFFFFFFFFFFFFFFFFL"), "-1L");
    invalid("4294967295i");
}

#[test]
fn calls_without_parentheses() {
    assert_eq!(one("println x"), "println(x)");
    assert_eq!(one("println x + 1, y"), "println((Add x 1), y)");
    assert_eq!(one("a.b c"), "a.b(c)");
    assert_eq!(one("println !x"), "println((Not x))");
    assert_eq!(one("x = foo 1"), "(= x foo(1))");
    // These continue the expression instead.
    assert_eq!(one("println -1"), "(Subtract println 1)");
    assert_eq!(one("println (1) + 2"), "(Add println(1) 2)");
    assert_eq!(one("println [1]"), "(at println 1)");
    assert_eq!(counts("println\nx"), (2, 0));
    unsupported("1 2");
    unsupported("(println) 1");
    unsupported("f (1), 2");
    unsupported("a b c d");
    unsupported("a(b) c");
}

#[test]
fn line_breaks() {
    assert_eq!(one("a\n  .b()\n  .c"), "a.b().c");
    assert_eq!(one("a &&\nb"), "(And a b)");
    assert_eq!(one("a\n&& b"), "(And a b)");
    assert_eq!(one("a ?\nb\n: c"), "(if a b c)");
    assert_eq!(counts("a\n- b"), (2, 0));
    assert_eq!(counts("a\n+ b"), (2, 0));
    assert_eq!(counts("a\n(b)"), (2, 0));
    assert_eq!(counts("if (a)\n\nb\n\nelse\nc"), (1, 0));
    assert_eq!(counts("if (a) b; else c"), (1, 0));
    assert_eq!(counts("return\n1"), (2, 0));
}

#[test]
fn declarations() {
    assert_eq!(counts("def a = 1, b\nint c\nString d = 'x'"), (3, 0));
    assert_eq!(
        counts("final e = 1; final int f = 2; var g = 3; val h = 4"),
        (4, 0)
    );
    assert_eq!(
        counts("def f(a, int b = 2) { a }\nint g() { 1 }\nvoid h() {}"),
        (0, 3)
    );
    assert_eq!(counts("String f(String s) { s }"), (0, 1));
    assert_eq!(counts("foo bar = 1"), (1, 0));
    assert_eq!(one("foo bar"), "foo(bar)");
    assert_eq!(one("var = 1"), "(= var 1)");
    assert_eq!(one("var(1)"), "var(1)");
    invalid("if (a) { def f() {} }");
    invalid("def");
    invalid("void x = 1");
}

#[test]
fn loops_and_switches() {
    assert_eq!(counts("for (i in 1..3) a"), (1, 0));
    assert_eq!(counts("for (int i : a) { }"), (1, 0));
    assert_eq!(counts("for (def i in a) { }"), (1, 0));
    assert_eq!(
        counts("for (int i = 0, j = 1; i < 3; i++, j--) { }"),
        (1, 0)
    );
    assert_eq!(counts("for (;;) { break }"), (1, 0));
    assert_eq!(counts("x: while (a) { continue x }"), (1, 0));
    assert_eq!(counts("do { a } while (b)"), (1, 0));
    assert_eq!(
        counts("switch (a) { case 1: case 2: b; break\n default: c }"),
        (1, 0)
    );
    invalid("switch (a) { default: 1; case 1: 2 }");
    assert_eq!(
        one("x = switch (a) { case b, c -> 2; default -> 3 }"),
        "(= x (switch a 3))"
    );
    assert_eq!(
        counts("switch (a) { case b -> { yield 1 }; default -> d }"),
        (1, 0)
    );
    invalid("x = switch (a) { case 1 -> { b; c }; default -> 3 }");
    invalid("x = switch (a) { case 1: 2; default -> 3 }");
    invalid("x = switch (a) { }");
    invalid("while (a");
}

#[test]
fn strings_with_values() {
    assert_eq!(
        one(r#""a${1 + 2}b$c.d!""#),
        r#"(gstring "a" (Add 1 2) "b" c.d "!")"#
    );
    assert_eq!(
        one(r#""${"${x}"}""#),
        r#"(gstring "" (gstring "" x "") "")"#
    );
    assert_eq!(one(r#""${-> x}""#), r#"(gstring "" { -> x} "")"#);
}

#[test]
fn lists_and_maps() {
    assert_eq!(one("[]"), "[]");
    assert_eq!(one("[:]"), "[]");
    assert_eq!(one("[1, 2,]"), "[1, 2]");
    assert_eq!(one("[\n1,\n2\n]"), "[1, 2]");
    assert_eq!(one("[*a, 1]"), "[*a, 1]");
    assert_eq!(
        one("[a: 1, 'b': 2, 3: 4, (c): 5, if: 6]"),
        r#"["a": 1, "b": 2, 3: 4, c: 5, "if": 6]"#
    );
    assert_eq!(one(r#"["$a": 1, *: b]"#), r#"[(gstring "" a ""): 1, *: b]"#);
    assert_eq!(one("[a ? b : c]"), "[(if a b c)]");
    assert_eq!(one("[[1, 2]: 3]"), "[[1, 2]: 3]");
    assert_eq!(one("a[1, 2]"), "(at a [1, 2])");
    assert_eq!(one("a[1..2]"), "(at a (range 1 2))");
    assert_eq!(one("a?[1]"), "(at? a 1)");
    assert_eq!(one("[1, 2].size()"), "[1, 2].size()");
    unsupported("[a.b: 1]");
    invalid("[1, 2");
    invalid("[a: 1, 2]");
}

#[test]
fn arguments() {
    assert_eq!(one("f(a: 1, 2, b: 3)"), r#"f(["a": 1, "b": 3], 2)"#);
    assert_eq!(one("f a: 1, b: 2"), r#"f(["a": 1, "b": 2])"#);
    assert_eq!(one("f(*a, 1)"), "f(*a, 1)");
    assert_eq!(one("f(a ? b : c)"), "f((if a b c))");
    assert_eq!(one("a*.b"), "a*.b");
    assert_eq!(one("a*.b(1)"), "a*.b(1)");
    assert_eq!(one("a.&b"), "a.&b");
    assert_eq!(one("A::b"), "A.&b");
    assert_eq!(one("f(1)(2)"), "(f(1))(2)");
    assert_eq!(one("a[0](2)"), "((at a 0))(2)");
    assert_eq!(one("this.x"), "this.x");
}

#[test]
fn closures() {
    assert_eq!(one("x = { it }"), "(= x {it -> it})");
    assert_eq!(one("x = { -> 1 }"), "(= x { -> 1})");
    assert_eq!(one("{ a, b -> a }"), "{a, b -> a}");
    assert_eq!(
        one("x = { int a, List<String> b = [1] -> a }"),
        "(= x {a, b -> a})"
    );
    assert_eq!(one("x = { a,\n b ->\n a\n b }"), "(= x {a, b -> a; b})");
    assert_eq!(one("x.each { it }"), "x.each({it -> it})");
    assert_eq!(one("x.each { it }.size()"), "x.each({it -> it}).size()");
    assert_eq!(one("f(1) { it }"), "f(1, {it -> it})");
    assert_eq!(one("f { 1 } { 2 }"), "f({it -> 1}, {it -> 2})");
    assert_eq!(one("f 1, { 2 }"), "f(1, {it -> 2})");
    assert_eq!(one("f a { 2 }"), "f(a({it -> 2}))");
    assert_eq!(one("{ 1 }()"), "({it -> 1})()");
    assert_eq!(one("x = a -> a + 1"), "(= x {a -> (Add a 1)})");
    assert_eq!(one("x = (a, b) -> { a }"), "(= x {a, b -> a})");
    assert_eq!(one("x = () -> 1"), "(= x { -> 1})");
    assert_eq!(one("f(a -> a, 1)"), "f({a -> a}, 1)");
    assert_eq!(counts("{ f(); x = { a -> a } }"), (1, 0));
    assert_eq!(counts("{\n f()\n}"), (1, 0));
    unsupported("(f) { 1 }");
    unsupported("(f)(1)");
    invalid("x = { a -> ");
}

#[test]
fn closures_know_the_names_they_share() {
    let script = parse("def f(a) { { -> b; { -> c } } }\nd = { e -> it; { it; g } }").unwrap();
    let names = |names: &std::collections::BTreeSet<String>| {
        names.iter().cloned().collect::<Vec<_>>().join(" ")
    };
    assert_eq!(names(&script.functions[0].captured), "b c");
    assert_eq!(names(&script.captured), "e g it");
}

#[test]
fn several_variables_at_once() {
    assert_eq!(counts("def (a, int b) = c"), (1, 0));
    assert_eq!(counts("(a, b) = [b, a]"), (1, 0));
    assert_eq!(counts("List<Map<String, Integer>> x = y"), (1, 0));
    assert_eq!(one("a =~ /b/"), r#"(Find a "b")"#);
    assert_eq!(one("a ==~ /b/ && c"), r#"(And (Match a "b") c)"#);
    assert_eq!(one("~/b/"), r#"(BitNot "b")"#);
    unsupported("def (a, *b) = c");
}

#[test]
fn classes_and_exceptions() {
    for source in [
        "class A { }",
        "public class A { }",
        "trait T { }",
        "import groovy.transform.*",
        "import groovy.transform.Canonical\n@Canonical class A { }",
        "import java.util.List",
        "import java.util.regex.Pattern as P; println 1",
        "@groovy.transform.Immutable final class A { }",
        "try { } catch (e) { }",
        "new A()",
        "def <T> T f() { }",
    ] {
        parse(source).unwrap_or_else(|e| panic!("{source}: {e:?}"));
    }
    assert_eq!(one("new A(1) { }"), "(new A(1) {...})");
    assert_eq!(one("a.@b"), "a.@b");
}

#[test]
fn later_features_are_not_syntax_errors() {
    for source in [
        "@Canonical(includes = 'a') class A { }",
        "if (true) { @Field x = 1 }",
        "x = (List<?>) y",
        "static f() { }",
        "x instanceof String s",
        "for (int i, var v in x) { }",
        "++1",
        "(a) = b",
        "\"${if (a) b}\"",
    ] {
        unsupported(source);
    }
}

#[test]
fn syntax_errors() {
    for source in [
        "def x = )",
        "String f()",
        "assert a = 1",
        "1 +",
        "(1",
        "a.",
        "f(1",
        "if a",
        "}",
        "1 = 2",
        "f() = 1",
        "x = 'a",
        "\"${a\"",
    ] {
        invalid(source);
    }
}

#[test]
fn unreadable_tokens_come_first() {
    let error = parse("def x = )\n'unclosed").expect_err("two errors");
    assert_eq!(error.span().start, 10);
}

#[test]
fn deep_nesting_is_refused() {
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(check_deep_nesting)
        .expect("a thread")
        .join()
        .expect("no overflow");
}

fn check_deep_nesting() {
    unsupported(&"(".repeat(100_000));
    unsupported(&"!".repeat(100_000));
    unsupported(&"{".repeat(100_000));
    unsupported(&format!("a{}", " + a".repeat(100_000)));
    unsupported(&format!("a{}", ".b".repeat(100_000)));
    unsupported(&format!("{}a", "(int) ".repeat(100_000)));
    unsupported(&"if (a) ".repeat(100_000));
    unsupported(&"a = ".repeat(100_000));
    parse(&format!("a{}", " + a".repeat(300))).expect("a long sum");
    parse(&format!("{}a{}", "(".repeat(100), ")".repeat(100))).expect("many parentheses");
}
