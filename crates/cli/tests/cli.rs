//! Runs the built binary.

use std::fs;
use std::process::{Command, Output};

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
    let output = rustgroovy(&["-e", "println 1; def list = [1]"]);
    assert_eq!(output.status.code(), Some(3));
    assert!(output.stdout.is_empty());
    assert!(stderr(&output).contains("not supported yet: list and map literals"));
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

    let output = check("def list = [1, 2]\n");
    assert_eq!(output.status.code(), Some(3));
    assert!(stderr(&output).contains("not supported yet: list and map literals"));
}

#[test]
fn writes_a_report() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("a.groovy");
    let report = dir.path().join("report.json");
    fs::write(&script, "println args\n").unwrap();
    let (script, report) = (script.to_str().unwrap(), report.to_str().unwrap());

    let output = rustgroovy(&["--report", report, script, "-x", "--flag"]);
    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    assert_eq!(
        fs::read_to_string(report).unwrap(),
        r#"{"status":"unsupported","feature":"`args`"}"#
    );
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
