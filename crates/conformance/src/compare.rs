//! Decides whether two outcomes agree.

use rustgroovy_diagnostics::Ending;

use crate::case::Outcome;

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    /// Refused with a clear message, which is allowed.
    Unsupported(String),
    /// Wrong behavior, which never is.
    Mismatch(String),
}

pub fn compare(expected: &Outcome, actual: &Outcome) -> Verdict {
    if let Ending::Unsupported { feature } = &actual.ending {
        // Output printed before giving up still has to be right.
        return if expected.stdout.starts_with(&actual.stdout) {
            Verdict::Unsupported(feature.clone())
        } else {
            Verdict::Mismatch(difference(&expected.stdout, &actual.stdout))
        };
    }
    if expected.stdout != actual.stdout {
        Verdict::Mismatch(difference(&expected.stdout, &actual.stdout))
    } else if expected.ending != actual.ending {
        Verdict::Mismatch(format!(
            "ended differently\n  expected: {:?}\n  actual:   {:?}",
            expected.ending, actual.ending
        ))
    } else {
        Verdict::Pass
    }
}

/// Describes the first line that differs.
fn difference(expected: &str, actual: &str) -> String {
    let (mut left, mut right) = (expected.split('\n'), actual.split('\n'));
    let mut number = 1;
    loop {
        match (left.next(), right.next()) {
            (a, b) if a == b && a.is_some() => number += 1,
            (a, b) => {
                let show = |line: Option<&str>| line.map_or("<end>".into(), |l| format!("{l:?}"));
                return format!(
                    "output differs at line {number}\n  expected: {}\n  actual:   {}",
                    show(a),
                    show(b)
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(stdout: &str, ending: Ending) -> Outcome {
        Outcome {
            stdout: stdout.into(),
            ending,
        }
    }

    fn unsupported() -> Ending {
        Ending::Unsupported {
            feature: "x".into(),
        }
    }

    #[test]
    fn equal_outcomes_pass() {
        let a = outcome("1\n", Ending::Completed);
        assert_eq!(compare(&a, &a), Verdict::Pass);
    }

    #[test]
    fn output_and_ending_both_count() {
        let expected = outcome("1\n2\n", Ending::Completed);
        let Verdict::Mismatch(text) = compare(&expected, &outcome("1\n3\n", Ending::Completed))
        else {
            panic!("different output passed");
        };
        assert!(text.contains("line 2"), "{text}");

        let threw = outcome("1\n2\n", Ending::CompileError { line: Some(1) });
        assert!(matches!(compare(&expected, &threw), Verdict::Mismatch(_)));
    }

    #[test]
    fn a_missing_final_newline_is_a_mismatch() {
        let expected = outcome("1\n", Ending::Completed);
        let actual = outcome("1", Ending::Completed);
        assert!(matches!(compare(&expected, &actual), Verdict::Mismatch(_)));
    }

    #[test]
    fn giving_up_excuses_missing_output_but_not_wrong_output() {
        let expected = outcome("1\n2\n", Ending::Completed);
        assert!(matches!(
            compare(&expected, &outcome("1\n", unsupported())),
            Verdict::Unsupported(_)
        ));
        assert!(matches!(
            compare(&expected, &outcome("9\n", unsupported())),
            Verdict::Mismatch(_)
        ));
    }
}
