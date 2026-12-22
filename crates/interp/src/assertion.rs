//! Power assertions: the message of a failed `assert` shows the values of the
//! parts of its condition below them, as Groovy's `AssertionRenderer` does.

use rustgroovy_diagnostics::Diagnostic;
use rustgroovy_runtime::{
    Fault, Host, Object, Text, Value, class_name, identity, inspect, to_java_text, to_text,
};
use rustgroovy_sema::hir::{Expr, ExprKind, Stmt};

use crate::exec::is_unsupported;
use crate::{Interpreter, Result, at};

const POWER_ERROR: &str = "org.codehaus.groovy.runtime.powerassert.PowerAssertionError";
const NEWLINE: u16 = b'\n' as u16;
const RETURN: u16 = b'\r' as u16;

impl Interpreter<'_> {
    /// Runs an `assert`.
    #[inline(never)]
    pub(crate) fn assert(&mut self, statement: &Stmt) -> Result<()> {
        let Stmt::Assert {
            condition,
            message,
            text,
            values,
        } = statement
        else {
            unreachable!("the compiler lists assertions only");
        };
        let mark = self.records.len();
        let result = match (self.condition(condition), text) {
            (Ok(true), _) => Ok(()),
            (Err(fault), _) => Err(fault),
            (Ok(false), Err(feature)) => {
                Err(Box::new(Diagnostic::unsupported(*feature, condition.span)).into())
            }
            (Ok(false), Ok(text)) => {
                let fault = match message {
                    Some(message) if !matches!(message.kind, ExprKind::Null) => {
                        self.failed_with_message(message, text, values)
                    }
                    _ => self
                        .power_message(text, mark)
                        .map(|message| Fault::exception(POWER_ERROR, message)),
                };
                Err(at(condition.span)(fault.unwrap_or_else(|fault| fault)))
            }
        };
        self.records.truncate(mark);
        result
    }

    /// The fault of a failed `assert condition : message`.
    fn failed_with_message(
        &mut self,
        message: &Expr,
        condition: &str,
        values: &[(String, Expr)],
    ) -> Result<Box<Fault>> {
        let mut text = condition.to_owned();
        for (index, (name, value)) in values.iter().enumerate() {
            let value = self.eval(value)?;
            let value = to_text(self, value)?.to_output();
            let before = if index == 0 { ". Values: " } else { ", " };
            text += &format!("{before}{name} = {value}");
        }
        let message = self.eval(message)?;
        let is_empty = match self.heap().object(message) {
            Some(Object::String(text)) => text.is_empty(),
            _ => message == Value::Null,
        };
        if is_empty {
            return Ok(Fault::exception(POWER_ERROR, text));
        }
        self.kept.push(message);
        let message = to_java_text(self, message)?.to_output();
        let text = format!("{message}. Expression: {text}");
        Ok(Fault::exception("java.lang.AssertionError", text))
    }

    fn power_message(&mut self, text: &str, mark: usize) -> Result<String> {
        let mut records = self.records[mark..].to_vec();
        // Stable, so that of the values in one column the last one stays last.
        records.sort_by_key(|&(column, _)| std::cmp::Reverse(column));
        let mut lines: Vec<Vec<u16>> = vec![text.encode_utf16().collect(), Vec::new()];
        // Where the free space of each line ends. Nothing is placed on the first
        // line below the text.
        let mut starts = vec![0, 0];
        for (index, &(column, value)) in records.iter().enumerate() {
            // The same column holds the parts of one expression. Only the
            // outermost one, which is recorded last, shows.
            if records.get(index + 1).is_some_and(|next| next.0 == column) {
                continue;
            }
            let shown = self.shown(value)?;
            let parts = split_lines(&shown);
            let end = match parts.as_slice() {
                [only] => column + only.len(),
                _ => usize::MAX,
            };
            let mut placed = false;
            for line in 1..lines.len() {
                if end < starts[line] {
                    place(&mut lines[line], &shown, column);
                    starts[line] = column;
                    placed = true;
                    break;
                }
                place(&mut lines[line], &[u16::from(b'|')], column);
                if line > 1 {
                    starts[line] = column + 1;
                }
            }
            if !placed {
                for part in parts {
                    let mut line = Vec::new();
                    place(&mut line, part, column);
                    lines.push(line);
                    starts.push(column);
                }
            }
        }
        Ok(String::from_utf16_lossy(&lines.join(&NEWLINE)))
    }

    /// The text of a value in the message.
    fn shown(&mut self, value: Value) -> Result<Vec<u16>> {
        let text = if value.as_instance(self.heap()).is_some() {
            self.instance_text(value)
        } else {
            inspect(self, value)
        };
        match text {
            Ok(text) => Ok(text.units().collect()),
            Err(fault) if is_unsupported(&fault) => Err(fault),
            Err(_) => Err(Box::new(Fault::Unsupported(
                "the message of a failed `assert` with a value whose text fails".into(),
            ))),
        }
    }

    fn instance_text(&mut self, value: Value) -> Result<Text> {
        let object = format!("{}@{:x}", class_name(self, value), identity(value));
        let text = self.invoke(value, "toString", &[])?;
        let text = match text {
            Value::Null => format!("{object} (toString() == null)").as_str().into(),
            _ => to_text(self, text)?,
        };
        Ok(match text.len() {
            0 => format!("{object} (toString() == \"\")").as_str().into(),
            _ => text,
        })
    }
}

/// Splits a text into lines like Java's `split`, which drops empty lines at
/// the end.
fn split_lines(units: &[u16]) -> Vec<&[u16]> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut index = 0;
    while index < units.len() {
        if matches!(units[index], NEWLINE | RETURN) {
            parts.push(&units[start..index]);
            if units[index] == RETURN && units.get(index + 1) == Some(&NEWLINE) {
                index += 1;
            }
            start = index + 1;
        }
        index += 1;
    }
    if parts.is_empty() {
        return vec![units];
    }
    parts.push(&units[start..]);
    while parts.last().is_some_and(|part| part.is_empty()) {
        parts.pop();
    }
    parts
}

/// Writes text over a line from a column that is counted from 1.
fn place(line: &mut Vec<u16>, text: &[u16], column: usize) {
    if line.len() < column {
        line.resize(column, u16::from(b' '));
    }
    let start = column - 1;
    let end = (start + text.len()).min(line.len());
    line.splice(start..end, text.iter().copied());
}
