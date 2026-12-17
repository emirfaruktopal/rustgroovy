//! Runs the same scripts on Apache Groovy and on this implementation and
//! compares what they do. See `docs/compatibility.md`.

mod case;
mod compare;
mod oracle;
mod subject;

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
        Command::Check { filter, bin } => check(filter.as_deref().unwrap_or(""), bin),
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

fn check(filter: &str, binary: Option<PathBuf>) -> Result<bool> {
    let mut cases = all_cases()?;
    cases.retain(|case| case.name.contains(filter));
    if cases.is_empty() {
        return Err(format!("no case matches {filter:?}").into());
    }
    let binary = match binary {
        Some(binary) => binary.canonicalize()?,
        None => subject::build()?,
    };

    let (mut passed, mut unsupported, mut mismatched) = (0, 0, 0);
    for case in &cases {
        let expected = case.expected()?;
        let verdict = match subject::run(&binary, &case.script) {
            Ok(actual) => compare(&expected, &actual),
            Err(error) => Verdict::Mismatch(error.to_string()),
        };
        match verdict {
            Verdict::Pass => {
                passed += 1;
                println!("pass         {}", case.name);
            }
            Verdict::Unsupported(feature) => {
                unsupported += 1;
                println!("unsupported  {} ({feature})", case.name);
            }
            Verdict::Mismatch(reason) => {
                mismatched += 1;
                println!("MISMATCH     {}: {reason}", case.name);
            }
        }
    }
    println!("\n{passed} passed, {unsupported} unsupported, {mismatched} mismatched");
    Ok(mismatched == 0)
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
