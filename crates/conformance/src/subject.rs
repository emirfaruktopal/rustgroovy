//! Runs scripts on this implementation.

use std::env;
use std::fs;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use rustgroovy_diagnostics::Ending;
use serde::Deserialize;

use crate::Result;
use crate::case::{Case, Outcome};

const TIMEOUT: Duration = Duration::from_secs(10);

/// Builds the command line interface and returns the path of the binary.
pub fn build() -> Result<PathBuf> {
    #[derive(Deserialize)]
    struct Message {
        executable: Option<PathBuf>,
    }

    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command
        .args([
            "build",
            "--quiet",
            "--package=rustgroovy",
            "--bin=rustgroovy",
        ])
        .arg("--message-format=json")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stderr(Stdio::inherit());
    if !cfg!(debug_assertions) {
        command.arg("--release");
    }
    let output = command.output()?;
    if !output.status.success() {
        return Err("building the command line interface failed".into());
    }
    String::from_utf8(output.stdout)?
        .lines()
        .filter_map(|line| serde_json::from_str::<Message>(line).ok()?.executable)
        .next_back()
        .ok_or_else(|| "cargo did not report a binary".into())
}

/// Runs the script of `case` with `binary`.
///
/// An error means the process broke its contract: it crashed, hung, or its
/// report and exit code disagree.
pub fn run(binary: &Path, case: &Case, always_collect: bool) -> Result<Outcome> {
    let dir = tempfile::tempdir()?;
    let path = |name| dir.path().join(name);
    // Scripts that write files start in an empty directory.
    let work = path("work");
    fs::create_dir(&work)?;

    // Writing to files instead of pipes means the child can never block on us.
    let mut child = Command::new(std::path::absolute(binary)?)
        .args(always_collect.then_some("--always-collect"))
        // These use classes of Java itself, which need no class path.
        .args(case.name.starts_with("jvm/").then_some("--classpath=."))
        .arg("--report")
        .args([path("report"), std::path::absolute(&case.script)?])
        .current_dir(&work)
        // The recorded results are from this time zone.
        .env("TZ", "UTC")
        .stdin(Stdio::null())
        .stdout(File::create(path("stdout"))?)
        .stderr(File::create(path("stderr"))?)
        .spawn()?;
    let deadline = Instant::now() + TIMEOUT;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() > deadline {
            child.kill()?;
            child.wait()?;
            return Err(format!("did not finish in {} s", TIMEOUT.as_secs()).into());
        }
        thread::sleep(Duration::from_millis(1));
    };

    let Ok(report) = fs::read_to_string(path("report")) else {
        let stderr = fs::read(path("stderr"))?;
        let stderr = String::from_utf8_lossy(&stderr);
        return Err(format!("no report ({status})\n{stderr}").into());
    };
    let ending: Ending = serde_json::from_str(&report)?;
    if status.code() != Some(ending.exit_code().into()) {
        return Err(format!("reported {ending:?} but stopped with {status}").into());
    }
    let mut stdout = String::from_utf8(fs::read(path("stdout"))?)?;
    if cfg!(windows) {
        // `println` ends lines as the platform does, also in Java. The results
        // are recorded on Linux.
        stdout = stdout.replace("\r\n", "\n");
    }
    Ok(Outcome { stdout, ending })
}
