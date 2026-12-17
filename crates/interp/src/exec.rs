use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_runtime::{Class, Cursor, Object, RangeItems, Value, cast, is_case, to_text};
use rustgroovy_sema::hir::{Case, Expr, Items, Stmt, Variable};

use rustgroovy_stdlib::get_at;

use crate::{Interpreter, Result, at, default_value};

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
        let kept = self.kept.len();
        for statement in statements {
            let flow = self.statement(statement)?;
            self.kept.truncate(kept);
            match flow {
                Flow::Next => {}
                flow => return Ok(flow),
            }
        }
        Ok(Flow::Next)
    }

    fn statement(&mut self, statement: &Stmt) -> Result<Flow> {
        let kept = self.kept.len();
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
                if let Round::Leave(flow) = self.round(body, kept)? {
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
                shared,
                items,
                body,
            } => return self.for_in((*slot, *class, *shared), items, body),
            Stmt::AssignMany { variables, value } => self.assign_many(variables, value)?,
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

    /// Runs the body of a loop once, after forgetting all but `kept` values.
    fn round(&mut self, body: &[Stmt], kept: usize) -> Result<Round> {
        self.kept.truncate(kept);
        self.safepoint();
        Ok(match self.block(body)? {
            Flow::Next | Flow::Continue(0) => Round::Next,
            Flow::Break(0) => Round::Leave(Flow::Next),
            Flow::Break(level) => Round::Leave(Flow::Break(level - 1)),
            Flow::Continue(level) => Round::Leave(Flow::Continue(level - 1)),
            flow @ Flow::Return(..) => Round::Leave(flow),
        })
    }

    fn for_in(
        &mut self,
        (slot, class, shared): (usize, Class, bool),
        items: &Items,
        body: &[Stmt],
    ) -> Result<Flow> {
        let top = self.stack.len();
        let kept = self.kept.len();
        let (mut items, span) = match items {
            Items::Range(range) => {
                let span = range.from.span.to(range.to.span);
                let (from, to) = self.bounds(range)?;
                // The range keeps its bounds.
                self.stack.extend([from, to]);
                let exclude = (range.exclude_from, range.exclude_to);
                let items = RangeItems::new(self, from, to, exclude).map_err(at(span))?;
                (Iter::Range(items), span)
            }
            Items::Value(expr) => {
                let value = self.eval(expr)?;
                self.stack.push(value);
                let cursor = if let Some(Object::GString(_)) = self.state.heap.object(value) {
                    Cursor::of_text(to_text(self, value).map_err(at(expr.span))?)
                } else {
                    Cursor::new(self, value).map_err(at(expr.span))?
                };
                (Iter::Value(cursor), expr.span)
            }
        };
        let flow = loop {
            let item = match &mut items {
                Iter::Value(cursor) => cursor.next(self),
                Iter::Range(range) => range.next(self),
            };
            let Some(item) = item.map_err(at(span))? else {
                break Flow::Next;
            };
            if let Iter::Range(_) = items {
                // The next item is computed from this one.
                self.stack.truncate(top + 2);
                self.stack.push(item);
            }
            let item = cast(self, item, class).map_err(at(span))?;
            self.declare(slot, shared, item);
            if let Round::Leave(flow) = self.round(body, kept)? {
                break flow;
            }
        };
        self.stack.truncate(top);
        Ok(flow)
    }

    /// `(a, b) = value`
    fn assign_many(&mut self, variables: &[(Variable, bool)], expr: &Expr) -> Result<()> {
        let top = self.stack.len();
        let value = self.eval(expr)?;
        self.stack.push(value);
        if value.is(&self.state.heap, Class::Map) || value.is(&self.state.heap, Class::Set) {
            let feature = "multiple assignment from this value";
            return Err(Box::new(Diagnostic::unsupported(feature, expr.span)));
        }
        for (index, (variable, declare)) in variables.iter().enumerate() {
            let index = Value::Integer(index as i32);
            let item = get_at(self, value, index).map_err(at(expr.span))?;
            if *declare {
                self.declare_variable(*variable, Some(item))
            } else {
                self.write(*variable, item)
            }
            .map_err(at(expr.span))?;
        }
        self.stack.truncate(top);
        Ok(())
    }

    /// Gives a new variable its first value.
    pub(crate) fn declare_variable(
        &mut self,
        variable: Variable,
        value: Option<Value>,
    ) -> rustgroovy_runtime::Result<()> {
        let (slot, class, shared) = match variable {
            Variable::Local(slot, class) => (slot, class, false),
            Variable::Shared(slot, class) => (slot, class, true),
            Variable::Global(index) => {
                self.state.globals[index] = Some(value.unwrap_or(Value::Null));
                return Ok(());
            }
        };
        let value = match value {
            Some(value) => cast(self, value, class)?,
            None => default_value(class),
        };
        self.declare(slot, shared, value);
        Ok(())
    }

    fn switch(&mut self, subject: &Expr, cases: &[Case]) -> Result<Flow> {
        let subject = self.eval(subject)?;
        let top = self.stack.len();
        self.stack.push(subject);
        let mut start = None;
        for (index, case) in cases.iter().enumerate() {
            if let Some(value) = &case.value {
                let case_span = value.span;
                let value = self.eval(value)?;
                if is_case(self, value, subject).map_err(at(case_span))? {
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
    Value(Cursor),
    Range(RangeItems),
}
