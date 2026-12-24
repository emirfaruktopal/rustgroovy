//! Uses the crate as a library.

use std::thread;

use rustgroovy::{ErrorKind, Script};

#[test]
fn output_before_an_exception_stays() {
    let mut output = Vec::new();
    let error = Script::new("println 'before'\nthrow new IllegalStateException('no')")
        .name("dir/a.groovy")
        .run(&mut output)
        .unwrap_err();
    assert_eq!(output, b"before\n");
    assert_eq!(error.line(), Some(2));
    let kind = ErrorKind::Exception {
        class: "java.lang.IllegalStateException".into(),
        message: Some("no".into()),
    };
    assert_eq!(*error.kind(), kind);
    assert!(error.to_string().contains("dir/a.groovy:2:"), "{error}");
}

#[test]
fn checking_finds_errors_without_running() {
    let error = Script::new("println 1\nnew Date()").check().unwrap_err();
    assert!(
        matches!(error.kind(), ErrorKind::Unsupported { feature } if feature.contains("Date")),
        "{error}"
    );
    assert_eq!(error.line(), Some(2));
    let error = Script::new("def x = (").check().unwrap_err();
    assert_eq!(*error.kind(), ErrorKind::Invalid);
    assert_eq!(Script::new("throw new Exception()").check(), Ok(()));
}

#[test]
fn the_name_gives_the_class() {
    let script = Script::new("println missing");
    for (script, class) in [
        (script.clone(), "Script1"),
        (script.name("dir/report.groovy"), "report"),
    ] {
        let error = script.run(&mut Vec::new()).unwrap_err();
        let message = format!("No such property: missing for class: {class}\n");
        assert!(error.to_string().contains(&message), "{error}");
    }
}

#[test]
fn deep_recursion_is_an_exception() {
    let error = rustgroovy::run("def f(n) { f(n + 1) + 1 }\nf(0)").unwrap_err();
    assert!(
        matches!(error.kind(), ErrorKind::Exception { class, .. } if class == "java.lang.StackOverflowError"),
        "{error}"
    );
}

#[test]
fn scripts_run_at_the_same_time() {
    thread::scope(|scope| {
        for n in 0..4 {
            scope.spawn(move || {
                let code = format!("x = {n}; 1000.times {{ x += 1 }}; print x");
                assert_eq!(rustgroovy::run(&code), Ok((n + 1000).to_string()));
            });
        }
    });
}
