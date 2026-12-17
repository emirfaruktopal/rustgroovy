//! Test scripts and the recorded results next to them.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use rustgroovy_diagnostics::Ending;
use serde::{Deserialize, Serialize};

use crate::Result;

/// What a script did: the part that must be the same on both sides.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    pub stdout: String,
    pub ending: Ending,
}

/// The contents of a `.expected.json` file.
#[derive(Serialize, Deserialize)]
struct Recorded {
    /// Detects a script that was edited without recording it again.
    script_hash: String,
    #[serde(flatten)]
    outcome: Outcome,
}

pub struct Case {
    /// Path below the test directory without the extension, such as `core/division`.
    pub name: String,
    pub script: PathBuf,
}

impl Case {
    pub fn expected_path(&self) -> PathBuf {
        self.script.with_extension("expected.json")
    }

    /// Reads the recorded outcome and checks that it belongs to this script.
    pub fn expected(&self) -> Result<Outcome> {
        let path = self.expected_path();
        let json = fs::read_to_string(&path).map_err(|e| {
            format!(
                "{}: no recorded result ({e}); run `cargo conformance record`",
                self.name
            )
        })?;
        let recorded: Recorded =
            serde_json::from_str(&json).map_err(|e| format!("{}: {e}", path.display()))?;
        if recorded.script_hash != self.hash()? {
            return Err(format!(
                "{}: the script changed after it was recorded; run `cargo conformance record`",
                self.name
            )
            .into());
        }
        Ok(recorded.outcome)
    }

    pub fn record(&self, outcome: Outcome) -> Result<()> {
        let recorded = Recorded {
            script_hash: self.hash()?,
            outcome,
        };
        let json = serde_json::to_string_pretty(&recorded)? + "\n";
        Ok(fs::write(self.expected_path(), json)?)
    }

    fn hash(&self) -> Result<String> {
        Ok(format!("{:016x}", fnv1a(&fs::read(&self.script)?)))
    }
}

/// 64-bit FNV-1a: unlike the standard library's hasher, its values never change.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Finds every script below `root`, sorted by name.
pub fn discover(root: &Path) -> Result<Vec<Case>> {
    let mut files = BTreeSet::new();
    collect_files(root, &mut files)?;

    let mut cases = Vec::new();
    for path in &files {
        let name = path.strip_prefix(root)?.with_extension("");
        let name = name.to_string_lossy().replace('\\', "/");
        if path.extension().is_some_and(|e| e == "groovy") {
            // The file name becomes the script's class name, which shows up in
            // output, so stick to names Groovy does not have to mangle.
            let valid = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "_/".contains(c);
            if !name.chars().all(valid) {
                return Err(format!("{name}: use only a-z, 0-9 and _ in script names").into());
            }
            cases.push(Case {
                name,
                script: path.clone(),
            });
        } else if let Some(script) = name.strip_suffix(".expected")
            && !files.contains(&root.join(script).with_extension("groovy"))
        {
            return Err(format!("{} has no script", path.display()).into());
        }
    }
    Ok(cases)
}

fn collect_files(dir: &Path, files: &mut BTreeSet<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry?.path();
        if path.is_dir() {
            collect_files(&path, files)?;
        } else {
            files.insert(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn completed() -> Outcome {
        Outcome {
            stdout: "1\n".into(),
            ending: Ending::Completed,
        }
    }

    #[test]
    fn editing_a_script_invalidates_its_result() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.groovy"), "println 1").unwrap();
        let case = &discover(dir.path()).unwrap()[0];
        assert!(case.expected().is_err(), "nothing recorded yet");
        case.record(completed()).unwrap();
        assert_eq!(case.expected().unwrap(), completed());
        fs::write(&case.script, "println 2").unwrap();
        assert!(case.expected().is_err());
    }

    #[test]
    fn rejects_bad_names_and_orphaned_results() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a-b.groovy");
        fs::write(&file, "").unwrap();
        assert!(discover(dir.path()).is_err());
        fs::remove_file(file).unwrap();
        fs::write(dir.path().join("a.expected.json"), "").unwrap();
        assert!(discover(dir.path()).is_err());
    }

    /// Keeps `cargo test` from passing with stale results, without a JVM.
    #[test]
    fn every_case_in_the_repository_has_a_current_result() {
        for case in discover(&crate::cases_dir()).unwrap() {
            let outcome = case.expected().unwrap();
            assert!(
                !matches!(outcome.ending, Ending::Unsupported { .. }),
                "{}",
                case.name
            );
        }
    }
}
