//! Benchmarks for CodSpeed, of the parts of the program on their own.
//! `codspeed.yml` in the root has the scripts of `cargo speed`, run by the
//! whole program. Run these as `CONTRIBUTING.md` describes.
//!
//! - `run` times the interpreter alone, on the examples in
//!   `tests/conformance/scripts`, parsed and resolved before.
//! - `parse` and `resolve` time the two steps before it, on the same examples.
//! - `startup` times all steps for a short script that uses the library.
//!
//! The library builds its tables of classes and methods on first use, once per
//! process. CodSpeed's CPU simulation and memory instruments measure each
//! benchmark once, in a process of its own, so all benchmarks but `startup` do
//! their work once before they are measured. `startup` then shows what each
//! run of the program pays for these tables. Other tools that repeat a
//! benchmark measure it with the tables already built.

use std::thread;

use divan::Bencher;
use rustgroovy_interp::Options;
use rustgroovy_sema::hir;

macro_rules! example {
    ($name:literal) => {
        include_str!(concat!(
            "../../../tests/conformance/scripts/",
            $name,
            ".groovy"
        ))
    };
}

/// Longer scripts that use many features. `organize_files` is left out
/// because it writes files.
const EXAMPLES: &[(&str, &str)] = &[
    ("access_log", example!("access_log")),
    ("bank_accounts", example!("bank_accounts")),
    ("build_dsl", example!("build_dsl")),
    ("json_inventory", example!("json_inventory")),
    ("mail_template", example!("mail_template")),
    ("matrix_and_primes", example!("matrix_and_primes")),
    ("project_plan", example!("project_plan")),
    ("sales_report", example!("sales_report")),
    ("text_statistics", example!("text_statistics")),
];

const EXAMPLE_NAMES: [&str; EXAMPLES.len()] = names(EXAMPLES);

const fn names<const N: usize>(scripts: &[(&'static str, &str)]) -> [&'static str; N] {
    let mut names = [""; N];
    let mut i = 0;
    while i < N {
        names[i] = scripts[i].0;
        i += 1;
    }
    names
}

fn source(name: &str) -> &'static str {
    let found = EXAMPLES.iter().find(|(n, _)| *n == name);
    found.map(|(_, source)| *source).expect("a script")
}

/// What the tests in `crates/interp/tests/run.rs` give the interpreter.
const STACK: usize = 64 << 20;

fn options() -> Options {
    Options {
        class: "bench".into(),
        stack: STACK,
        always_collect: false,
        args: Vec::new(),
    }
}

fn program(source: &str) -> hir::Program {
    let script = rustgroovy_parser::parse(source).expect("a valid script");
    rustgroovy_sema::resolve(&script, "bench").expect("a resolved script")
}

/// Runs a script and returns what it prints.
fn execute(program: &hir::Program, options: &Options) -> Vec<u8> {
    let mut out = Vec::new();
    rustgroovy_interp::run(program, options, &mut out).expect("the script to finish");
    out
}

fn main() {
    // Scripts need more stack than the main thread has, as in the program.
    thread::Builder::new()
        .stack_size(STACK + (32 << 20))
        .spawn(divan::main)
        .expect("a thread")
        .join()
        .expect("no panic");
}

#[divan::bench(args = EXAMPLE_NAMES)]
fn run(bencher: Bencher, name: &str) {
    let program = program(source(name));
    let options = options();
    execute(&program, &options);
    bencher.bench_local(|| execute(&program, &options));
}

#[divan::bench(args = EXAMPLE_NAMES)]
fn parse(bencher: Bencher, name: &str) {
    let source = source(name);
    execute(&program(source), &options());
    bencher.bench_local(|| rustgroovy_parser::parse(divan::black_box(source)).expect("a script"));
}

#[divan::bench(args = EXAMPLE_NAMES)]
fn resolve(bencher: Bencher, name: &str) {
    let source = source(name);
    execute(&program(source), &options());
    let script = rustgroovy_parser::parse(source).expect("a script");
    bencher.bench_local(|| rustgroovy_sema::resolve(divan::black_box(&script), "bench"));
}

const STARTUP: &str = "println(['b', 'c', 'a'].sort().join(', ').toUpperCase())";

#[divan::bench]
fn startup() -> Vec<u8> {
    execute(&program(divan::black_box(STARTUP)), &options())
}
