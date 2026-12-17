use serde::{Deserialize, Serialize};

/// How running a script ended.
///
/// The command line writes this as JSON for the conformance runner, and the
/// recorded results of Apache Groovy use the same form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Ending {
    /// The script ran to its end.
    Completed,
    /// An exception escaped the script.
    Exception {
        /// Fully qualified Java class name.
        class: String,
        /// The exception's message, if it has one.
        message: Option<String>,
    },
    /// The source is not a valid Groovy program.
    CompileError {
        /// 1-based line of the first error, if known.
        line: Option<u32>,
    },
    /// The program may be valid, but needs something not implemented yet.
    Unsupported {
        /// What is missing.
        feature: String,
    },
}

impl Ending {
    /// The process exit code for this ending.
    ///
    /// Apache Groovy exits with 1 for both exceptions and compile errors.
    /// `Unsupported` has its own code so that it cannot be mistaken for a
    /// failure of the script itself.
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Completed => 0,
            Self::Exception { .. } | Self::CompileError { .. } => 1,
            Self::Unsupported { .. } => 3,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_form_is_stable() {
        let ending = Ending::Exception {
            class: "java.lang.ArithmeticException".into(),
            message: None,
        };
        let json =
            r#"{"status":"exception","class":"java.lang.ArithmeticException","message":null}"#;
        assert_eq!(serde_json::to_string(&ending).unwrap(), json);
        assert_eq!(serde_json::from_str::<Ending>(json).unwrap(), ending);
    }
}
