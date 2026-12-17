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
    let output = rustgroovy(&["-e", "println 1"]);
    assert_eq!(output.status.code(), Some(3));
    assert!(output.stdout.is_empty());
    assert!(stderr(&output).contains("not supported yet: running scripts"));
}

#[test]
fn check_only_looks_at_the_syntax() {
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
        r#"{"status":"unsupported","feature":"running scripts"}"#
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
