//! Command-line interface.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, BufWriter, IsTerminal, LineWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;

use clap::{Parser, Subcommand};
use rustgroovy_diagnostics::{Diagnostic, Ending, SourceFile};
use rustgroovy_interp::Options;
use rustgroovy_jvm::Jvm;

use crate::{STACK, class_name, repl, source, with_stack};

/// Runs Groovy scripts without a JVM.
#[derive(Parser)]
#[command(name = "rustgroovy", version, args_conflicts_with_subcommands = true)]
#[command(arg_required_else_help = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    /// Run CODE instead of a file
    #[arg(short = 'e', value_name = "CODE")]
    code: Option<String>,

    /// Let the script use the Java classes in these directories and JAR files.
    /// Needs Java 17 or later, from `JAVA_HOME` or the `PATH`
    #[arg(long, value_name = "PATHS", global = true)]
    classpath: Option<OsString>,

    /// Write how the run ended to PATH as JSON (used by the conformance runner)
    #[arg(long, value_name = "PATH", hide = true, global = true)]
    report: Option<PathBuf>,

    /// Collect garbage as often as possible (used to test the collector)
    #[arg(long, hide = true, global = true)]
    always_collect: bool,

    /// Script to run, followed by its arguments
    #[arg(value_name = "SCRIPT", trailing_var_arg = true)]
    script: Vec<String>,
}

#[derive(Subcommand)]
enum Command {
    /// Check a script without running it
    Check {
        /// Script to check
        script: PathBuf,
    },
    /// Run code line by line and show its value
    Repl,
}

/// Runs the command line of this process.
pub fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(ending) => ExitCode::from(ending.exit_code()),
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<Ending, String> {
    // With `-e`, there is no script before them.
    let args = cli.script.get(usize::from(cli.code.is_none())..);
    let options = |name: &str| Options {
        class: class_name(name),
        // Collecting takes longer the more calls are active.
        stack: if cli.always_collect {
            STACK / 64
        } else {
            STACK
        },
        always_collect: cli.always_collect,
        args: args.unwrap_or_default().to_vec(),
    };
    if let Some(Command::Repl) = cli.command {
        let options = options("repl");
        return with_stack(|| {
            let mut out = LineWriter::new(io::stdout());
            let java = jvm(cli.classpath.as_deref());
            repl::run(&mut io::stdin().lock(), &mut out, &options, java)
        })?
        .map(|()| Ending::Completed)
        .map_err(|e| format!("cannot read or write: {e}"));
    }
    let (source, check_only) = match (cli.command, cli.code, cli.script.first()) {
        (Some(Command::Check { script }), ..) => (read(&script)?, true),
        (Some(Command::Repl), ..) => unreachable!("handled above"),
        (None, Some(code), _) => (source("-e", code)?, false),
        (None, None, Some(script)) => (read(Path::new(script))?, false),
        (None, None, None) => return Err("no script given".into()),
    };

    let options = options(source.name());
    let class_path = cli.classpath.as_deref();
    let result = with_stack(|| execute(&source, check_only, &options, class_path))??;
    let ending = match result {
        Ok(()) => Ending::Completed,
        Err(diagnostic) => {
            eprintln!("{}", diagnostic.render(&source, io::stderr().is_terminal()));
            diagnostic.ending(&source)
        }
    };
    if let Some(path) = cli.report {
        write_report(&path, &ending)?;
    }
    Ok(ending)
}

fn jvm(class_path: Option<&OsStr>) -> Option<Rc<Jvm>> {
    class_path.map(|class_path| Rc::new(Jvm::new(class_path)))
}

/// Runs or checks a script. Fails with a message if there is no JVM for it.
fn execute(
    source: &SourceFile,
    check_only: bool,
    options: &Options,
    class_path: Option<&OsStr>,
) -> Result<Result<(), Diagnostic>, String> {
    let java = jvm(class_path);
    if check_only {
        return crate::execute(source, options, java, None);
    }
    let stdout = io::stdout().lock();
    let mut out: Box<dyn Write> = if stdout.is_terminal() {
        Box::new(LineWriter::new(stdout))
    } else {
        Box::new(BufWriter::new(stdout))
    };
    crate::execute(source, options, java, Some(&mut out))
}

fn read(path: &Path) -> Result<SourceFile, String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    source(&path.display().to_string(), text)
}

fn write_report(path: &Path, ending: &Ending) -> Result<(), String> {
    serde_json::to_string(ending)
        .map_err(io::Error::from)
        .and_then(|json| fs::write(path, json))
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}
