//! Command-line interface.

mod repl;

use std::fs;
use std::io::{self, BufWriter, IsTerminal, LineWriter, Write};
use std::panic;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;

use clap::{Parser, Subcommand};
use rustgroovy_diagnostics::{Diagnostic, Ending, SourceFile};
use rustgroovy_interp::Options;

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

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(ending) => ExitCode::from(ending.exit_code()),
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<Ending, String> {
    let options = |name: &str| Options {
        class: class_name(name),
        // Collecting takes longer the more calls are active.
        stack: if cli.always_collect {
            STACK / 64
        } else {
            STACK
        },
        always_collect: cli.always_collect,
    };
    if let Some(Command::Repl) = cli.command {
        let options = options("repl");
        return with_stack(|| {
            let mut out = LineWriter::new(io::stdout());
            repl::run(&mut io::stdin().lock(), &mut out, &options)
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
    let result = with_stack(|| execute(&source, check_only, &options))?;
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

/// Runs or checks a script.
fn execute(source: &SourceFile, check_only: bool, options: &Options) -> Result<(), Diagnostic> {
    let script = rustgroovy_parser::parse(source.text())?;
    let program = rustgroovy_sema::resolve(&script, &options.class)?;
    if check_only {
        return Ok(());
    }
    let stdout = io::stdout().lock();
    let mut out: Box<dyn Write> = if stdout.is_terminal() {
        Box::new(LineWriter::new(stdout))
    } else {
        Box::new(BufWriter::new(stdout))
    };
    let result = rustgroovy_interp::run(&program, options, &mut out);
    // Java ignores errors when printing as well.
    let _ = out.flush();
    result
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

fn read(path: &Path) -> Result<SourceFile, String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    source(&path.display().to_string(), text)
}

fn source(name: &str, text: String) -> Result<SourceFile, String> {
    SourceFile::new(name, text).ok_or_else(|| format!("{name} is larger than 4 GiB"))
}

fn write_report(path: &Path, ending: &Ending) -> Result<(), String> {
    serde_json::to_string(ending)
        .map_err(io::Error::from)
        .and_then(|json| fs::write(path, json))
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}
