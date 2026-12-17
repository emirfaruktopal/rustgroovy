use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_runtime::{Class, Value, cast, is_case};
use rustgroovy_sema::hir::{Case, Expr, Items, Stmt};

use crate::range::RangeItems;
use crate::{Interpreter, Result, at};

/// What to do after a statement.
enum Flow {
    Next,
    /// Leaves as many loops and switches as given, and one more.
    Break(usize),
    /// Leaves as many loops and switches as given, and continues the next one.
    Continue(usize),
    /// Returns a value from the place where it was computed.
    Return(Value, Span),
}

/// What a loop does after its body.
enum Round {
    Next,
    Leave(Flow),
}

impl Interpreter<'_> {
    /// Runs the statements of a method and returns what it returns, or `None`
    /// if it ends without `return`.
    pub(crate) fn body(&mut self, statements: &[Stmt]) -> Result<Option<(Value, Span)>> {
        Ok(match self.block(statements)? {
            Flow::Return(value, span) => Some((value, span)),
            _ => None,
        })
    }

    fn block(&mut self, statements: &[Stmt]) -> Result<Flow> {
        for statement in statements {
            match self.statement(statement)? {
                Flow::Next => {}
                flow => return Ok(flow),
            }
        }
        Ok(Flow::Next)
    }

    fn statement(&mut self, statement: &Stmt) -> Result<Flow> {
        match statement {
            Stmt::Expr(expr) => {
                self.eval(expr)?;
            }
            Stmt::Block(statements) => return self.block(statements),
            Stmt::If {
                condition,
                then,
                otherwise,
            } => {
                let branch = if self.condition(condition)? {
                    then
                } else {
                    otherwise
                };
                return self.block(branch);
            }
            Stmt::Loop {
                before,
                body,
                update,
                after,
            } => loop {
                if let Some(condition) = before
                    && !self.condition(condition)?
                {
                    break;
                }
                if let Round::Leave(flow) = self.round(body)? {
                    return Ok(flow);
                }
                for expr in update {
                    self.eval(expr)?;
                }
                if let Some(condition) = after
                    && !self.condition(condition)?
                {
                    break;
                }
            },
            Stmt::ForIn {
                slot,
                class,
                items,
                body,
            } => return self.for_in(*slot, *class, items, body),
            Stmt::Switch { subject, cases } => return self.switch(subject, cases),
            Stmt::Break(level) => return Ok(Flow::Break(*level)),
            Stmt::Continue(level) => return Ok(Flow::Continue(*level)),
            Stmt::Return(Some(expr)) => {
                return Ok(Flow::Return(self.eval(expr)?, expr.span));
            }
            Stmt::Return(None) => return Ok(Flow::Return(Value::Null, Span::new(0, 0))),
            Stmt::Assert { condition, .. } => {
                if !self.condition(condition)? {
                    let feature = "the message of a failed `assert`";
                    return Err(Box::new(Diagnostic::unsupported(feature, condition.span)));
                }
            }
        }
        Ok(Flow::Next)
    }

    /// Runs the body of a loop once.
    fn round(&mut self, body: &[Stmt]) -> Result<Round> {
        self.safepoint();
        Ok(match self.block(body)? {
            Flow::Next | Flow::Continue(0) => Round::Next,
            Flow::Break(0) => Round::Leave(Flow::Next),
            Flow::Break(level) => Round::Leave(Flow::Break(level - 1)),
            Flow::Continue(level) => Round::Leave(Flow::Continue(level - 1)),
            flow @ Flow::Return(..) => Round::Leave(flow),
        })
    }

    fn for_in(&mut self, slot: usize, class: Class, items: &Items, body: &[Stmt]) -> Result<Flow> {
        let (expr, range) = match items {
            Items::Value(expr) => (expr, None),
            Items::Range(range) => (&range.from, Some(range)),
        };
        let top = self.stack.len();
        let mut items = match range {
            Some(range) => {
                let span = range.from.span.to(range.to.span);
                let (from, to) = self.bounds(range)?;
                // The range keeps its bounds.
                self.stack.extend([from, to]);
                let exclude = (range.exclude_from, range.exclude_to);
                Iter::Range(RangeItems::new(&mut self.heap, from, to, exclude).map_err(at(span))?)
            }
            None => {
                let value = self.eval(expr)?;
                if value == Value::Null {
                    Iter::Once(None)
                } else if value.is_text(&self.heap) {
                    Iter::Text(value.to_text(&self.heap), 0)
                } else {
                    Iter::Once(Some(value))
                }
            }
        };
        let flow = loop {
            let item = match &mut items {
                Iter::Once(item) => item.take(),
                Iter::Text(text, at) if *at < text.len() => {
                    *at += 1;
                    Some(self.heap.string(text.slice(*at - 1, *at)))
                }
                Iter::Text(..) => None,
                Iter::Range(range) => range.next(&mut self.heap).map_err(at(expr.span))?,
            };
            let Some(item) = item else {
                break Flow::Next;
            };
            if let Iter::Range(_) = items {
                // The next item is computed from this one.
                self.stack.truncate(top + 2);
                self.stack.push(item);
            }
            let item = cast(&mut self.heap, item, class).map_err(at(expr.span))?;
            self.stack[self.base + slot] = item;
            if let Round::Leave(flow) = self.round(body)? {
                break flow;
            }
        };
        self.stack.truncate(top);
        Ok(flow)
    }

    fn switch(&mut self, subject: &Expr, cases: &[Case]) -> Result<Flow> {
        let subject = self.eval(subject)?;
        let top = self.stack.len();
        self.stack.push(subject);
        let mut start = None;
        for (index, case) in cases.iter().enumerate() {
            if let Some(value) = &case.value {
                let value = self.eval(value)?;
                if is_case(&self.heap, value, subject) {
                    start = Some(index);
                    break;
                }
            }
        }
        self.stack.truncate(top);
        let start = start.or_else(|| cases.iter().position(|case| case.value.is_none()));
        let Some(start) = start else {
            return Ok(Flow::Next);
        };
        for case in &cases[start..] {
            match self.block(&case.body)? {
                Flow::Next => {}
                Flow::Break(0) => break,
                Flow::Break(level) => return Ok(Flow::Break(level - 1)),
                Flow::Continue(level) => return Ok(Flow::Continue(level - 1)),
                flow @ Flow::Return(..) => return Ok(flow),
            }
        }
        Ok(Flow::Next)
    }
}

/// The items that a `for` loop goes through.
enum Iter {
    Once(Option<Value>),
    Text(rustgroovy_runtime::Text, usize),
    Range(RangeItems),
}
