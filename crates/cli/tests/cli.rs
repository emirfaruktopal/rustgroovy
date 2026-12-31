//! Runs the built binary.

use std::fs;
use std::io::Write;
use std::process::{Command, Output, Stdio};

fn rustgroovy(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rustgroovy"))
        .args(args)
        .output()
        .expect("the binary starts")
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("messages are UTF-8")
}

#[test]
fn prints_its_version() {
    let output = rustgroovy(&["--version"]);
    assert!(output.status.success());
    assert!(output.stdout.starts_with(b"rustgroovy "));
}

#[test]
fn unsupported_scripts_exit_with_3_and_print_nothing_to_stdout() {
    let output = rustgroovy(&["-e", "println 1; new Timer()"]);
    assert_eq!(output.status.code(), Some(3));
    assert!(output.stdout.is_empty());
    assert!(stderr(&output).contains("not supported yet: the type Timer"));
}

#[test]
fn runs_code_and_files() {
    let output = rustgroovy(&["-e", "print 6 * 7"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(output.stdout, b"42");

    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("a.groovy");
    fs::write(&script, "#!/usr/bin/env rustgroovy\nprint 'é'\n").unwrap();
    let output = rustgroovy(&[script.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(output.stdout, "é".as_bytes());
}

#[test]
fn exceptions_exit_with_1_and_show_the_place() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("a.groovy");
    fs::write(&script, "print 'before'\nprintln 1 / 0\n").unwrap();
    let output = rustgroovy(&[script.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, b"before");
    let message = stderr(&output);
    assert!(
        message.contains("java.lang.ArithmeticException: Division by zero"),
        "{message}"
    );
    assert!(message.contains("a.groovy:2:9"), "{message}");
}

#[test]
fn check_does_not_run_the_script() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("a.groovy");
    let check = |text: &str| {
        fs::write(&script, text).unwrap();
        rustgroovy(&["check", script.to_str().unwrap()])
    };

    let output = check("println 1 / 0\n");
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(output.stdout.is_empty());

    let output = check("def x = 1\ndef y = )\n");
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("a.groovy:2:9"),
        "{}",
        stderr(&output)
    );

    let output = check("new Timer()\n");
    assert_eq!(output.status.code(), Some(3));
    assert!(stderr(&output).contains("not supported yet: the type Timer"));
}

#[test]
fn writes_a_report() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("a.groovy");
    let report = dir.path().join("report.json");
    fs::write(&script, "println binding\n").unwrap();
    let (script, report) = (script.to_str().unwrap(), report.to_str().unwrap());

    let output = rustgroovy(&["--report", report, script, "-x", "--flag"]);
    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    assert_eq!(
        fs::read_to_string(report).unwrap(),
        r#"{"status":"unsupported","feature":"`binding`"}"#
    );
}

#[test]
fn scripts_get_their_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("a.groovy");
    let code = "def last() { args[-1] }\nprintln args\nprintln args.length\nprintln last()\n";
    fs::write(&script, code).unwrap();
    let output = rustgroovy(&[script.to_str().unwrap(), "a", "-x", "b c"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(stdout.replace("\r\n", "\n"), "[a, -x, b c]\n3\nb c\n");
    let output = rustgroovy(&["-e", "print args", "q"]);
    assert_eq!(output.stdout, b"[q]");
}

#[cfg(unix)]
#[test]
fn the_current_time_is_that_of_the_time_zone() {
    let now = |zone: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_rustgroovy"))
            .args(["-e", "print java.time.LocalDateTime.now()"])
            .env("TZ", zone)
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    // POSIX counts the hours to the west, so the second is five hours ahead.
    let (start, end) = (now("UTC0"), now("AAA-5"));
    let code = format!(
        "import java.time.*
         def between = Duration.between(LocalDateTime.parse('{start}'), LocalDateTime.parse('{end}'))
         print between.toMinutes() == 300"
    );
    assert_eq!(rustgroovy(&["-e", &code]).stdout, b"true");
}

#[test]
fn missing_files_are_reported() {
    for args in [&["no_such.groovy"][..], &["check", "no_such.groovy"]] {
        let output = rustgroovy(args);
        assert_eq!(output.status.code(), Some(1));
        assert!(stderr(&output).contains("cannot read no_such.groovy"));
    }
}

#[test]
fn unknown_options_are_usage_errors() {
    let output = rustgroovy(&["--nope"]);
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
}

#[test]
fn java_classes_need_a_class_path_and_java() {
    let code = "print new Random(1).nextInt(1)";
    let output = rustgroovy(&["-e", code]);
    assert!(stderr(&output).contains("not supported yet: the type Random"));
    let output = rustgroovy(&["--classpath", ".", "-e", code]);
    assert_eq!(output.stdout, b"0", "{}", stderr(&output));

    let output = Command::new(env!("CARGO_BIN_EXE_rustgroovy"))
        .args(["--classpath", ".", "-e", code])
        .env("JAVA_HOME", "no_such_java")
        .output()
        .expect("the binary starts");
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("cannot start no_such_java"));
    // Without a Java class, nothing starts Java.
    let output = Command::new(env!("CARGO_BIN_EXE_rustgroovy"))
        .args(["--classpath", ".", "-e", "print 1"])
        .env("JAVA_HOME", "no_such_java")
        .output()
        .expect("the binary starts");
    assert_eq!(output.stdout, b"1", "{}", stderr(&output));
}

#[test]
fn faults_in_java_end_the_script_with_a_message() {
    for (code, expected) in [
        (
            "Objects.hash(new java.util.concurrent.ExecutionException(new Error()))",
            "passing this java.util.concurrent.ExecutionException to Java",
        ),
        ("Runtime.getRuntime().halt(4)", "Java ended, exit"),
        (
            "new Date(0).nope",
            "the property java.util.Date.nope of Java",
        ),
        (
            "new Date(0).fastTime",
            "the property java.util.Date.fastTime of Java",
        ),
        ("new Date(0).nope()", "the method java.util.Date.nope()"),
        (
            "new LinkedList([1]) + 2",
            "the method java.util.LinkedList.plus() of Groovy",
        ),
        (
            "def l = new LinkedList([1]); l.each { l << 2 }",
            "changing a collection of Java while Groovy goes through it",
        ),
        (
            "Map.of(1, 2).each { it.value = 3 }",
            "changing an entry of a Java map",
        ),
        (
            "new java.util.concurrent.atomic.AtomicInteger(3)",
            "objects of java.util.concurrent.atomic.AtomicInteger from Java",
        ),
        (
            "Objects.hash([1..2])",
            "passing objects of groovy.lang.IntRange to Java",
        ),
        (
            "Optional.of(1).map { \"a$it\" }",
            "passing objects of org.codehaus.groovy.runtime.GStringImpl to Java",
        ),
        (
            "new Thread({ print 1 }).start()",
            "closures that Java calls from another thread",
        ),
        (
            "def l = [1]; Collections.unmodifiableList(l)",
            "a collection from Java that shares its items with another one",
        ),
        ("class A extends Random {}", "extending java.util.Random"),
        (
            "def f(SortedMap m) {}; def f(Map m) {}; f(new TreeMap())",
            "choosing between methods for java.util.TreeMap if one takes java.util.SortedMap",
        ),
        (
            "def f(RandomAccess... lists) {}; f([1])",
            "collecting java.util.ArrayList in an array of java.util.RandomAccess",
        ),
        (
            "java.time.LocalDate.EPOCH.atStartOfDay(java.time.ZoneId.of('UTC'))",
            "the method LocalDate.atStartOfDay()",
        ),
        (
            "import a.B",
            "the class a.B, which is not on the class path",
        ),
    ] {
        let output = rustgroovy(&["--classpath", ".", "-e", code]);
        assert_eq!(output.status.code(), Some(3), "{code}");
        assert!(output.stdout.is_empty(), "{code}");
        let message = stderr(&output);
        assert!(message.contains(expected), "{message}");
    }
}

/// Types lines into the REPL and returns what it shows.
fn repl(lines: &str) -> (String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rustgroovy"))
        .args(["repl", "--always-collect"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the binary starts");
    let mut stdin = child.stdin.take().expect("a pipe");
    stdin.write_all(lines.as_bytes()).expect("it reads");
    drop(stdin);
    let output = child.wait_with_output().expect("it ends");
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let stdout = String::from_utf8(output.stdout.clone()).expect("UTF-8");
    (stdout.replace("\r\n", "\n"), stderr(&output))
}

#[test]
fn the_repl_keeps_variables_and_methods() {
    let (stdout, stderr) = repl(
        "int x = 5
x = 2.7; x
def next = { -> x++ }; 0
next()
x
y = 'g'
def f(a) {
  g(a)
}
def g(a) { y + a }
f(1)
def g(a) { a }
f(1)
def x = 'new'
next()
x
println 'out'
this.z = 8
z + 1
:quit
99
",
    );
    let expected = "===> 5
===> 2
===> 0
===> 2
===> 3
===> g
===> g1
===> 1
===> new
===> 3
===> new
out
===> null
===> 8
===> 9
";
    assert_eq!(stdout, expected);
    assert_eq!(stderr, "");
}

#[test]
fn the_repl_keeps_traits() {
    let (stdout, stderr) = repl(
        "trait T { def hi() { 'hi' } }
class A implements T {}
new A().hi()
",
    );
    assert_eq!(stdout, "===> hi\n");
    assert_eq!(stderr, "");
}

#[test]
fn the_repl_keeps_imports() {
    let (stdout, stderr) = repl(
        "import groovy.transform.Canonical
@Canonical class A { int a }
new A(1)
",
    );
    assert_eq!(stdout, "===> A(1)\n");
    assert_eq!(stderr, "");
}

#[test]
fn the_repl_goes_on_after_errors() {
    let (stdout, stderr) = repl(
        "def a = 1 / 0
a
)
def f = { ->
  nope
}; 1
'''x
y'''
f()
[1,


2
",
    );
    assert_eq!(stdout, "===> null\n===> 1\n===> x\ny\n===> 2\n");
    for message in [
        "java.lang.ArithmeticException: Division by zero\n --> repl:1:9",
        "unexpected `)`\n --> repl:3:1",
        "No such property: nope for class: repl\n --> repl:4:3",
        "unexpected end of input",
    ] {
        assert!(stderr.contains(message), "{message}\n{stderr}");
    }
}
