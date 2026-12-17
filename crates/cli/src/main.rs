//! Command-line interface.

use std::fs;
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use rustgroovy_diagnostics::{Diagnostic, Ending, SourceFile, Span};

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

    /// Script to run, followed by its arguments
    #[arg(value_name = "SCRIPT", trailing_var_arg = true)]
    script: Vec<String>,
}

#[derive(Subcommand)]
enum Command {
    /// Check a script's syntax without running it
    Check {
        /// Script to check
        script: PathBuf,
    },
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
    let (source, check_only) = match (cli.command, cli.code, cli.script.first()) {
        (Some(Command::Check { script }), ..) => (read(&script)?, true),
        (None, Some(code), _) => (source("-e", code)?, false),
        (None, None, Some(script)) => (read(Path::new(script))?, false),
        (None, None, None) => return Err("no script given".into()),
    };

    let result = rustgroovy_parser::parse(source.text()).and_then(|_| {
        if check_only {
            return Ok(());
        }
        // The interpreter replaces this.
        Err(Diagnostic::unsupported("running scripts", Span::new(0, 0)))
    });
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
