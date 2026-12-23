//! Reads code line by line and shows its value.

use std::io::{self, BufRead, IsTerminal, Write};
use std::rc::Rc;

use rustgroovy_diagnostics::{Diagnostic, SourceFile};
use rustgroovy_interp::{Options, State};
use rustgroovy_jvm::Jvm;
use rustgroovy_sema::Session;

const HELP: &str = "\
Type Groovy code to run it and see its value. Code that is not complete goes on
in the next line; two empty lines give it up. Variables, methods and closures
stay. As in a script, methods do not see variables declared with a type or `def`.

:help   show this text
:quit   leave, like the end of the input
";

/// Runs the code that `input` contains until it ends.
pub fn run(
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    options: &Options,
    java: Option<Rc<Jvm>>,
) -> io::Result<()> {
    let is_terminal = io::stdin().is_terminal() && io::stdout().is_terminal();
    if is_terminal {
        writeln!(
            out,
            "rustgroovy {}, :help for help",
            env!("CARGO_PKG_VERSION")
        )?;
    }
    let mut session = Session::new(&options.class, java.clone());
    let mut state = State::new(java);
    // All code that is still in use, so that messages can show it.
    let mut known = String::new();
    let mut code = String::new();
    loop {
        if is_terminal {
            let prompt = if code.is_empty() {
                "groovy> "
            } else {
                "......> "
            };
            write!(out, "{prompt}")?;
            out.flush()?;
        }
        let before = code.len();
        let is_end = input.read_line(&mut code)? == 0;
        match code.trim() {
            "" if is_end => break,
            "" => code.clear(),
            ":quit" => break,
            ":help" => {
                write!(out, "{HELP}")?;
                code.clear();
            }
            _ => {}
        }
        if code.is_empty() {
            continue;
        }
        if !code.ends_with('\n') {
            code.push('\n');
        }
        let gives_up = is_end || code.ends_with("\n\n\n") && code.len() == before + 1;
        let text = format!("{known}{code}");
        let Some(source) = SourceFile::new("repl", text) else {
            eprintln!("error: the code is larger than 4 GiB");
            break;
        };
        let script = match rustgroovy_parser::parse_from(source.text(), known.len()) {
            Err(diagnostic) if !gives_up && is_incomplete(&diagnostic, source.text()) => continue,
            script => script,
        };
        code.clear();
        let program = script.and_then(|script| session.resolve(&script, state.names()));
        let result = program.and_then(|program| {
            // Values can refer to this code from now on.
            source.text().clone_into(&mut known);
            state.run(program, options, out)
        });
        match result {
            Ok(Some(value)) => writeln!(out, "===> {}", value.to_output())?,
            Ok(None) => {}
            Err(diagnostic) => {
                out.flush()?;
                eprintln!("{}", diagnostic.render(&source, io::stderr().is_terminal()));
            }
        }
        out.flush()?;
    }
    Ok(())
}

/// Whether more lines could make the code valid.
fn is_incomplete(diagnostic: &Diagnostic, source: &str) -> bool {
    let start = diagnostic.span().start as usize;
    let opens_lines = ["'''", "\"\"\"", "$/", "/*"];
    start >= source.trim_end().len()
        || opens_lines
            .iter()
            .any(|open| source[start..].starts_with(open))
}
