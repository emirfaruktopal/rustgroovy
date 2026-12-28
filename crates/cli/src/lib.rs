//! Runs [Groovy](https://groovy-lang.org/) scripts without a JVM.
//!
//! This is an independent interpreter for a subset of Groovy, not affiliated with the
//! Apache Software Foundation. Most people use the command line:
//!
//! ```sh
//! cargo install --locked rustgroovy
//! rustgroovy -e 'println "Hello, ${1 + 1} times"'
//! ```
//!
//! This library runs scripts from a Rust program:
//!
//! ```
//! let output = rustgroovy::run("print([1, 2, 3].collect { it * 2 })")?;
//! assert_eq!(output, "[2, 4, 6]");
//! # Ok::<(), rustgroovy::Error>(())
//! ```
//!
//! [`Script`] also takes arguments, checks a script without running it, and writes the
//! output while the script runs:
//!
//! ```
//! use rustgroovy::Script;
//!
//! let script = Script::new("print \"Hello, ${args[0]}\"").args(["Ada"]);
//! script.check()?;
//!
//! let mut output = Vec::new();
//! script.run(&mut output)?;
//! assert_eq!(output, b"Hello, Ada");
//! # Ok::<(), rustgroovy::Error>(())
//! ```
//!
//! An [`Error`] says why a script stopped and where:
//!
//! ```
//! use rustgroovy::ErrorKind;
//!
//! let error = rustgroovy::run("def x = 0\nprintln 1 / x").unwrap_err();
//! assert_eq!(error.line(), Some(2));
//! match error.kind() {
//!     ErrorKind::Exception { class, .. } => assert_eq!(class, "java.lang.ArithmeticException"),
//!     _ => unreachable!(),
//! }
//! ```
//!
//! # Limits
//!
//! - Scripts are not isolated. They can read, change and delete files with the rights of
//!   your program, and nothing stops a script that runs forever. Do not run scripts that
//!   you do not trust.
//! - Something that is missing ends with [`ErrorKind::Unsupported`] instead of a guess. The
//!   [known differences](https://github.com/emirfaruktopal/rustgroovy/blob/main/docs/compatibility.md)
//!   from Apache Groovy are documented.
//! - Rust values and functions cannot be passed to a script, only text as `args`.
//! - The other `rustgroovy-*` crates are internal parts and can change in every version.

#![warn(missing_docs)]

mod command;
mod repl;

use std::fmt;
use std::io::Write;
use std::panic;
use std::rc::Rc;
use std::thread;

use rustgroovy_diagnostics::{Diagnostic, Kind, SourceFile, Span};
use rustgroovy_interp::{Options, State};
use rustgroovy_jvm::Jvm;

#[doc(hidden)]
pub use command::main;

/// Runs a script and returns what it prints. As in Java, `println` ends lines with
/// `\r\n` on Windows.
///
/// If the script fails, its output until then is lost. [`Script::run`] keeps it.
///
/// # Errors
///
/// If the script is not valid, needs something that is not supported, or throws an
/// exception.
pub fn run(code: &str) -> Result<String, Error> {
    let mut output = Vec::new();
    Script::new(code).run(&mut output)?;
    Ok(String::from_utf8_lossy(&output).into_owned())
}

/// A script with its name and arguments.
#[derive(Debug, Clone)]
pub struct Script {
    code: String,
    name: String,
    args: Vec<String>,
}

impl Script {
    /// A script with the name `Script1.groovy` and without arguments.
    pub fn new(code: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            name: "Script1.groovy".into(),
            args: Vec::new(),
        }
    }

    /// Sets the file name that errors show. The script's class is named after it.
    #[must_use]
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// Sets what the script gets as `args`.
    #[must_use]
    pub fn args(mut self, args: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.args = args.into_iter().map(Into::into).collect();
        self
    }

    /// Checks the script without running it.
    ///
    /// Many mistakes only show when a script runs, as in Groovy.
    ///
    /// # Errors
    ///
    /// If the script is not valid or needs something that is not supported.
    pub fn check(&self) -> Result<(), Error> {
        self.execute(None)
    }

    /// Runs the script on a thread of its own and waits for its end.
    ///
    /// The script prints to `out`, in many small writes. As in Java, it goes on if
    /// writing fails.
    ///
    /// # Errors
    ///
    /// If the script is not valid, needs something that is not supported, or throws an
    /// exception.
    pub fn run(&self, out: &mut (impl Write + Send)) -> Result<(), Error> {
        self.execute(Some(out))
    }

    fn execute(&self, out: Option<&mut (dyn Write + Send)>) -> Result<(), Error> {
        let source = source(&self.name, self.code.clone()).map_err(Error::other)?;
        let options = Options {
            class: class_name(&self.name),
            stack: STACK,
            always_collect: false,
            args: self.args.clone(),
        };
        with_stack(|| {
            execute(
                &source,
                &options,
                None,
                out.map(|out| out as &mut dyn Write),
            )
        })
        .and_then(|result| result)
        .map_err(Error::other)?
        .map_err(|diagnostic| Error::new(&diagnostic, &source))
    }
}

/// Why a script was rejected or stopped.
///
/// It is displayed like on the command line, with the place in the script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    kind: ErrorKind,
    line: Option<u32>,
    text: String,
}

/// The kinds of [`Error`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    /// The script is not valid. Apache Groovy would reject it too.
    Invalid,
    /// Apache Groovy may accept the script, but something is missing here.
    Unsupported {
        /// What is missing.
        feature: String,
    },
    /// The script threw an exception and did not catch it.
    Exception {
        /// The Java class with its package, for example `java.lang.ArithmeticException`.
        class: String,
        /// The message of the exception, if it has one.
        message: Option<String>,
    },
    /// The script could not start, for example because the system has no thread for it.
    NotStarted,
}

impl Error {
    fn new(diagnostic: &Diagnostic, source: &SourceFile) -> Self {
        Self {
            kind: match diagnostic.kind().clone() {
                Kind::Invalid => ErrorKind::Invalid,
                Kind::Unsupported { feature } => ErrorKind::Unsupported { feature },
                Kind::Exception { class, message } => ErrorKind::Exception { class, message },
            },
            line: Some(source.position(diagnostic.span().start).line),
            text: diagnostic.render(source, false),
        }
    }

    fn other(message: String) -> Self {
        Self {
            kind: ErrorKind::NotStarted,
            line: None,
            text: format!("error: {message}"),
        }
    }

    /// What went wrong.
    pub fn kind(&self) -> &ErrorKind {
        &self.kind
    }

    /// The line in the script, starting at 1. `None` if the script did not start.
    pub fn line(&self) -> Option<u32> {
        self.line
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl std::error::Error for Error {}

/// The stack that scripts can use. Java has enough for about 10,000 nested
/// calls by default, and here they need more space.
const STACK: usize = if cfg!(target_pointer_width = "64") {
    512 << 20
} else {
    64 << 20
};

/// What the parser and a single method can need in addition.
const STACK_RESERVE: usize = 32 << 20;

/// Calls a function on a thread with enough stack for scripts.
fn with_stack<T: Send>(call: impl FnOnce() -> T + Send) -> Result<T, String> {
    thread::scope(|scope| {
        thread::Builder::new()
            .stack_size(STACK + STACK_RESERVE)
            .spawn_scoped(scope, call)
            .map(|thread| thread.join().unwrap_or_else(|p| panic::resume_unwind(p)))
    })
    .map_err(|e| format!("cannot start a thread: {e}"))
}

/// Runs a script, or only checks it without `out`. Fails with a message if there is no
/// JVM for it.
fn execute(
    source: &SourceFile,
    options: &Options,
    java: Option<Rc<Jvm>>,
    out: Option<&mut dyn Write>,
) -> Result<Result<(), Diagnostic>, String> {
    let script = rustgroovy_parser::parse(source.text());
    let program = script.and_then(|script| {
        rustgroovy_sema::resolve_with_java(&script, &options.class, java.clone())
    });
    if let Some(failure) = java.as_ref().and_then(|java| java.failure()) {
        return Err(failure);
    }
    let (program, mut out) = match (program, out) {
        (Ok(program), Some(out)) => (program, out),
        (program, _) => return Ok(program.map(drop)),
    };
    let result = State::new(java.clone()).run(&program, options, &mut out);
    let failure = match (&result, java) {
        (Ok(_), Some(java)) => java.finish(&mut out),
        _ => None,
    };
    // Java ignores errors when printing as well.
    let _ = out.flush();
    Ok(match failure {
        Some(failure) => Err(Diagnostic::unsupported(failure, Span::new(0, 0))),
        None => result.map(drop),
    })
}

/// The class that Groovy would compile the script to.
fn class_name(path: &str) -> String {
    if path == "-e" {
        return "script_from_command_line".into();
    }
    let name = path.rsplit(['/', std::path::MAIN_SEPARATOR]).next();
    let name = name.unwrap_or(path);
    match name.rfind('.') {
        Some(dot) if dot > 0 => name[..dot].into(),
        _ => name.into(),
    }
}

fn source(name: &str, text: String) -> Result<SourceFile, String> {
    SourceFile::new(name, text).ok_or_else(|| format!("{name} is larger than 4 GiB"))
}
