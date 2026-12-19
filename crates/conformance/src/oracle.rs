//! Runs scripts on Apache Groovy.

use std::env;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use serde::Deserialize;

use crate::Result;
use crate::case::{Case, Outcome};

/// The release whose behavior is the target.
pub const GROOVY_VERSION: &str = "6.0.1";

/// Number and date formatting and even `toUpperCase()` depend on these.
const JAVA_OPTS: &str = "-Duser.language=en -Duser.country=US -Duser.timezone=UTC \
                         -Dfile.encoding=UTF-8 -Dstdout.encoding=UTF-8";

#[derive(Deserialize)]
pub struct OracleRun {
    groovy: String,
    /// The Java runtime, which also influences results.
    pub java: String,
    /// One outcome per case, in the same order.
    pub results: Vec<Outcome>,
}

/// Runs all `cases` in one JVM.
///
/// Uses the `groovy` on the `PATH`, or the one named by `$GROOVY`.
pub fn run(cases: &[Case]) -> Result<OracleRun> {
    let dir = tempfile::tempdir()?;
    let (result, list) = (dir.path().join("result.json"), dir.path().join("list.txt"));
    let work = dir.path().join("work");
    fs::create_dir(&work)?;
    let scripts: String = cases
        .iter()
        .map(|case| format!("{}\n", case.script.display()))
        .collect();
    fs::write(&list, scripts)?;

    let groovy = env::var_os("GROOVY").unwrap_or_else(|| "groovy".into());
    let output = Command::new(&groovy)
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("oracle/driver.groovy"))
        .args([&result, &list, &work])
        .current_dir(&work)
        .env("JAVA_OPTS", JAVA_OPTS)
        // Messages of the operating system, such as "No such file or
        // directory", are in its language.
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("cannot run {}: {e}", groovy.display()))?;

    // A script that calls System.exit ends the JVM before the file is written.
    let json = fs::read_to_string(&result).map_err(|_| {
        format!(
            "Apache Groovy stopped early ({}); does a script call System.exit?\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )
    })?;
    let run: OracleRun = serde_json::from_str(&json)?;
    if run.groovy != GROOVY_VERSION {
        return Err(format!("need Groovy {GROOVY_VERSION}, found {}", run.groovy).into());
    }
    if run.results.len() != cases.len() {
        return Err("Apache Groovy returned the wrong number of results".into());
    }
    Ok(run)
}
