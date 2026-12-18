//! Feeds damaged scripts to the parser and the resolver. They may refuse them,
//! but must not panic, hang or point outside of the source.
//!
//! `RUSTGROOVY_FUZZ_ROUNDS` sets the number of scripts and `RUSTGROOVY_FUZZ_SEED`
//! where the random numbers start.

use std::path::Path;
use std::{env, fs, thread};

use rustgroovy_parser::parse;
use rustgroovy_sema::resolve;

/// Pieces that are likely to change the meaning of what surrounds them.
const PIECES: &[&str] = &[
    "(",
    ")",
    "[",
    "]",
    "{",
    "}",
    "\"",
    "'",
    "\"\"\"",
    "'''",
    "/",
    "$/",
    "/$",
    "${",
    "$",
    "\\",
    "\n",
    ";",
    ",",
    ".",
    "?.",
    "..",
    "..<",
    "<..",
    "?",
    ":",
    "?:",
    "->",
    "=",
    "==",
    "+=",
    "++",
    "--",
    "-",
    "*",
    "**",
    "!",
    "!in",
    "~",
    "&",
    "&&",
    "<",
    "<=>",
    "<<",
    ">>>",
    " ",
    "//",
    "/*",
    "*/",
    "0x",
    "1",
    "1.5",
    "1e",
    "9999999999999999999",
    "L",
    "as",
    "in",
    "instanceof",
    "def",
    "int",
    "if",
    "else",
    "for",
    "while",
    "do",
    "switch",
    "case",
    "default",
    "break",
    "continue",
    "return",
    "assert",
    "class",
    "null",
    "true",
    "x",
    "Integer",
    "println",
    "@",
    "#",
    "é",
    "😀",
    "\u{0}",
    "\r",
    "\\u0041",
];

struct Random(u64);

impl Random {
    /// A number below `limit`.
    fn below(&mut self, limit: usize) -> usize {
        // SplitMix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        usize::try_from((mixed ^ (mixed >> 31)) % limit.max(1) as u64).expect("below a usize")
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

/// A place in the text where a character starts.
fn place(text: &str, random: &mut Random) -> usize {
    let at = random.below(text.len() + 1);
    (at..=text.len())
        .find(|&at| text.is_char_boundary(at))
        .expect("the end is a boundary")
}

fn damage(text: &mut String, other: &str, random: &mut Random) {
    let start = place(text, random);
    match random.below(5) {
        0 => text.insert_str(start, random.pick(PIECES)),
        1 => {
            let end = place(text, random).clamp(start, start + 12);
            if text.is_char_boundary(end) {
                text.replace_range(start..end, random.pick(PIECES));
            }
        }
        2 => {
            let end = place(text, random);
            text.replace_range(start.min(end)..start.max(end), "");
        }
        3 => text.truncate(start),
        _ => {
            let (a, b) = (place(other, random), place(other, random));
            text.insert_str(start, &other[a.min(b)..a.max(b)]);
        }
    }
}

fn check(text: &str) {
    let Err(diagnostic) = parse(text).and_then(|script| resolve(&script, "test")) else {
        return;
    };
    let span = diagnostic.span();
    assert!(span.start <= span.end && span.end as usize <= text.len());
}

fn scripts(dir: &Path, out: &mut Vec<String>) {
    for entry in fs::read_dir(dir).expect("a directory") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            scripts(&path, out);
        } else if path.extension().is_some_and(|e| e == "groovy") {
            out.push(fs::read_to_string(path).expect("UTF-8"));
        }
    }
}

fn number(name: &str, default: usize) -> usize {
    env::var(name).map_or(default, |value| value.parse().expect(name))
}

#[test]
fn damaged_scripts_do_not_panic() {
    let mut originals = Vec::new();
    let cases = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance");
    scripts(&cases, &mut originals);
    originals.sort();
    assert!(!originals.is_empty());

    let rounds = number("RUSTGROOVY_FUZZ_ROUNDS", 20_000);
    let mut random = Random(number("RUSTGROOVY_FUZZ_SEED", 1) as u64);
    let run = move || {
        for _ in 0..rounds {
            let mut text = originals[random.below(originals.len())].clone();
            for _ in 0..=random.below(4) {
                let other = &originals[random.below(originals.len())];
                damage(&mut text, other, &mut random);
            }
            let result = std::panic::catch_unwind(|| check(&text));
            assert!(result.is_ok(), "this script causes a panic:\n{text}");
        }
    };
    // The command line interface also has more stack than tests.
    let thread = thread::Builder::new().stack_size(64 << 20).spawn(run);
    assert!(thread.unwrap().join().is_ok());
}
