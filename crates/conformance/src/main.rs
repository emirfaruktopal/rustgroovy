//! Runs the same scripts on Apache Groovy and on this implementation and
//! compares what they do. See `docs/compatibility.md`.

mod case;
mod compare;
mod oracle;
mod subject;

use std::collections::BTreeSet;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};

use crate::case::{Case, Outcome};
use crate::compare::{Verdict, compare};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Compares this implementation with Apache Groovy.
#[derive(Parser)]
#[command(name = "conformance")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Compare this implementation with the recorded results (needs no JVM)
    Check {
        /// Only run cases whose name contains this text
        filter: Option<String>,
        /// Test this binary instead of building one
        #[arg(long)]
        bin: Option<PathBuf>,
        /// Collect garbage whenever possible, to find values that are freed
        /// too early
        #[arg(long)]
        always_collect: bool,
    },
    /// Run every case on Apache Groovy and record the results
    Record,
    /// Run every case on Apache Groovy and check that the recorded results hold
    Verify,
}

/// Where the recorded results come from.
#[derive(Serialize, Deserialize)]
struct Origin {
    groovy: String,
    java: String,
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Check {
            filter,
            bin,
            always_collect,
        } => check(filter.as_deref().unwrap_or(""), bin, always_collect),
        Command::Record => record(),
        Command::Verify => verify(),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn cases_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance")
}

fn origin_path() -> PathBuf {
    cases_dir().join("origin.json")
}

fn all_cases() -> Result<Vec<Case>> {
    let cases = case::discover(&cases_dir().canonicalize()?)?;
    if cases.is_empty() {
        return Err("no cases found".into());
    }
    Ok(cases)
}

/// The cases that may still be refused as unsupported. All others must pass.
fn pending_cases(cases: &[Case]) -> Result<BTreeSet<String>> {
    let path = cases_dir().join("pending.txt");
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let lines = text.lines().map(str::trim);
    let pending: BTreeSet<String> = lines
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect();
    match pending
        .iter()
        .find(|&name| cases.iter().all(|case| case.name != *name))
    {
        Some(name) => Err(format!("pending.txt: there is no case {name}").into()),
        None => Ok(pending),
    }
}

fn check(filter: &str, binary: Option<PathBuf>, always_collect: bool) -> Result<bool> {
    let mut cases = all_cases()?;
    let pending = pending_cases(&cases)?;
    cases.retain(|case| case.name.contains(filter));
    if cases.is_empty() {
        return Err(format!("no case matches {filter:?}").into());
    }
    let binary = match binary {
        Some(binary) => binary.canonicalize()?,
        None => subject::build()?,
    };

    let (mut passed, mut unsupported, mut mismatched) = (0, 0, 0);
    let mut problems = Vec::new();
    for case in &cases {
        let expected = case.expected()?;
        let verdict = match subject::run(&binary, &case.script, always_collect) {
            Ok(actual) => compare(&expected, &actual),
            Err(error) => Verdict::Mismatch(error.to_string()),
        };
        match verdict {
            Verdict::Pass => {
                passed += 1;
                if pending.contains(&case.name) {
                    problems.push(format!(
                        "{} passes now, remove it from pending.txt",
                        case.name
                    ));
                }
                println!("pass         {}", case.name);
            }
            Verdict::Unsupported(feature) => {
                unsupported += 1;
                if !pending.contains(&case.name) {
                    problems.push(format!("{} must pass, it is not in pending.txt", case.name));
                }
                println!("unsupported  {} ({feature})", case.name);
            }
            Verdict::Mismatch(reason) => {
                mismatched += 1;
                println!("MISMATCH     {}: {reason}", case.name);
            }
        }
    }
    println!("\n{passed} passed, {unsupported} unsupported, {mismatched} mismatched");
    for problem in &problems {
        println!("{problem}");
    }
    Ok(mismatched == 0 && problems.is_empty())
}

fn record() -> Result<bool> {
    let cases = all_cases()?;
    let run = oracle::run(&cases)?;
    for (case, outcome) in cases.iter().zip(run.results) {
        case.record(outcome)?;
    }
    let origin = Origin {
        groovy: oracle::GROOVY_VERSION.into(),
        java: run.java,
    };
    fs::write(origin_path(), serde_json::to_string_pretty(&origin)? + "\n")?;
    println!("recorded {} cases", cases.len());
    Ok(true)
}

fn verify() -> Result<bool> {
    let cases = all_cases()?;
    let origin: Origin = serde_json::from_str(&fs::read_to_string(origin_path())?)?;
    let run = oracle::run(&cases)?;
    if origin.java != run.java {
        println!(
            "note: recorded on Java {}, now running {}",
            origin.java, run.java
        );
    }
    let mut stale = 0;
    for (case, actual) in cases.iter().zip(&run.results) {
        let expected: Outcome = case.expected()?;
        if let Verdict::Mismatch(reason) = compare(&expected, actual) {
            stale += 1;
            println!("STALE  {}: {reason}", case.name);
        }
    }
    println!("{} cases verified, {stale} stale", cases.len());
    Ok(stale == 0)
}
