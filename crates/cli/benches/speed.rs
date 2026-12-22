//! Times the scripts in `benches/speed`. Run it with `cargo speed`, or with
//! `cargo speed /path/to/rustgroovy` to compare with another build. The path must
//! be absolute, because Cargo changes the directory.

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};
use std::{env, fs};

const ROUNDS: usize = 7;

/// How long a script takes and what it prints.
fn time(binary: &str, script: &Path) -> (Duration, Vec<u8>) {
    let start = Instant::now();
    let output = Command::new(binary).arg(script).output();
    let time = start.elapsed();
    let output = output.unwrap_or_else(|e| panic!("{binary}: {e}"));
    assert!(output.status.success(), "{binary} {script:?}: {output:?}");
    (time, output.stdout)
}

fn main() {
    // Cargo adds `--bench`.
    let other = env::args().skip(1).find(|arg| !arg.starts_with('-'));
    let binaries: Vec<String> = [env!("CARGO_BIN_EXE_rustgroovy").to_owned()]
        .into_iter()
        .chain(other)
        .collect();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("benches/speed");
    let entries = fs::read_dir(dir).expect("the scripts");
    let mut scripts: Vec<_> = entries
        .map(|entry| entry.expect("a script").path())
        .collect();
    scripts.sort();

    println!("median of {ROUNDS} runs in ms");
    println!("{:<10}{:>8}{:>8}", "", "this", "other");
    for script in scripts {
        let mut times = vec![Vec::new(); binaries.len()];
        for _ in 0..ROUNDS {
            // Alternating spreads changes of the machine's speed over both.
            let mut outputs = Vec::new();
            for (binary, times) in binaries.iter().zip(&mut times) {
                let (time, output) = time(binary, &script);
                times.push(time);
                outputs.push(output);
            }
            outputs.dedup();
            assert_eq!(outputs.len(), 1, "{script:?} prints something else");
        }
        let name = script.file_stem().unwrap_or_default().to_string_lossy();
        print!("{name:<10}");
        for times in &mut times {
            times.sort();
            print!("{:>8.1}", times[ROUNDS / 2].as_secs_f64() * 1e3);
        }
        println!();
    }
}
