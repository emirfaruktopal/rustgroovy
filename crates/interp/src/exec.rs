use rustgroovy_diagnostics::{Diagnostic, Kind, Span};
use rustgroovy_runtime::{
    Class, Cursor, Fault, Host, Instance, Object, RangeItems, Value, cast, is_case, to_text,
};
use rustgroovy_sema::hir::{Case, Catch, Expr, Items, Stmt, Variable};

use crate::{Interpreter, Result, at, default_value};

/// What to do after a statement.
pub(crate) enum Flow {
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

    #[inline(always)]
    pub(crate) fn statement(&mut self, statement: &Stmt) -> Result<Flow> {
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
            Stmt::Try {
                body,
                catches,
                finally,
            } => return self.try_statement(body, catches, finally),
            Stmt::With {
                resource,
                declaration,
                body,
            } => return self.with(*resource, declaration, body),
            Stmt::Throw(expr) => {
                let value = self.eval(expr)?;
                if value == Value::Null {
                    let message = "Cannot throw exception because \"null\" is null";
                    return Err(at(expr.span)(Fault::null_pointer(message)));
                }
                return Err(Box::new(Fault::Thrown(value, expr.span)));
            }
            Stmt::Assert {
                condition,
                message,
                text,
                values,
            } => self.assert(condition, message.as_ref(), text, values)?,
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
                // It can depend on an iterator that the value made.
                self.stack.push(cursor.source());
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
            return Err(Box::new(Diagnostic::unsupported(feature, expr.span)).into());
        }
        for (index, (variable, declare)) in variables.iter().enumerate() {
            let is_past = matches!(
                self.heap().object(value),
                Some(Object::Array(array)) if index >= array.items.len()
            );
            let index = Value::Integer(index as i32);
            let item = match is_past {
                true => Value::Null,
                false => self.get_index(value, index).map_err(at(expr.span))?,
            };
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

    fn try_statement(
        &mut self,
        body: &[Stmt],
        catches: &[Catch],
        finally: &[Stmt],
    ) -> Result<Flow> {
        let (top, kept) = (self.stack.len(), self.kept.len());
        let mut outcome = self.block(body);
        if let Err(fault) = outcome {
            self.stack.truncate(top);
            self.kept.truncate(kept);
            outcome = self.catch(fault, catches);
        }
        if finally.is_empty() {
            return outcome;
        }
        if outcome.as_ref().is_err_and(|fault| is_unsupported(fault)) {
            return outcome;
        }
        self.stack.extend(pending(&outcome));
        let flow = self.block(finally)?;
        self.stack.truncate(top);
        self.kept.truncate(kept);
        match flow {
            Flow::Next => outcome,
            flow => Ok(flow),
        }
    }

    /// Runs the first `catch` block that handles a fault.
    fn catch(&mut self, fault: Box<Fault>, catches: &[Catch]) -> Result<Flow> {
        if catches.is_empty() || is_unsupported(&fault) {
            return Err(fault);
        }
        let value = self.exception(&fault)?;
        let class = value.class(&self.state.heap).unwrap_or(Class::Object);
        let caught = catches
            .iter()
            .find(|catch| catch.classes.iter().any(|c| class.extends(*c)));
        let Some(catch) = caught else {
            return Err(fault);
        };
        self.declare(catch.slot, catch.shared, value);
        self.block(&catch.body)
    }

    /// The exception that a fault stands for, as a value.
    fn exception(&mut self, fault: &Fault) -> Result<Value> {
        let (class, message) = match fault {
            Fault::Thrown(value, _) => return Ok(*value),
            Fault::Exception { class, message } => (*class, message.clone()),
            Fault::Located(diagnostic) => match diagnostic.kind() {
                Kind::Exception { class, message } => (class.as_str(), message.clone()),
                _ => unreachable!("only exceptions are caught"),
            },
            Fault::Unsupported(_) => unreachable!("only exceptions are caught"),
        };
        let Some(class) = Class::named(class) else {
            return Err(Fault::unsupported(format!("catching {class}")));
        };
        let property = match &message {
            Some(message) if class.name() == "groovy.lang.MissingPropertyException" => {
                self.name_in_message(message)
            }
            _ => None,
        };
        let message = match message {
            Some(message) => self.state.heap.string(message),
            None => Value::Null,
        };
        let object = Object::Instance(Box::new(Instance {
            class,
            fields: [message, Value::Null].into_iter().chain(property).collect(),
            captured: Default::default(),
        }));
        Ok(self.state.heap.allocate(object))
    }

    /// The name that a `MissingPropertyException` keeps after its message and
    /// cause. Groovy keeps none if its message starts in another way.
    pub(crate) fn name_in_message(&mut self, message: &str) -> Option<Value> {
        let rest = message.strip_prefix("No such property: ")?;
        let (name, _) = rest.split_once(" for class: ")?;
        Some(self.state.heap.string(name))
    }

    /// `try (resource) { body }`
    fn with(&mut self, resource: Variable, declaration: &Expr, body: &[Stmt]) -> Result<Flow> {
        let top = self.stack.len();
        self.eval(declaration)?;
        let outcome = self.block(body);
        let resource = self.read(resource).map_err(at(declaration.span))?;
        if outcome.as_ref().is_err_and(|fault| is_unsupported(fault)) {
            return outcome;
        }
        self.stack.extend(pending(&outcome));
        self.stack.push(resource);
        let closed = match resource {
            Value::Null => Ok(Value::Null),
            _ => self
                .invoke(resource, "close", &[])
                .map_err(at(declaration.span)),
        };
        self.stack.truncate(top);
        match (outcome, closed) {
            (Err(_), Err(other)) if is_unsupported(&other) => Err(other),
            // Java adds the exception of `close` to the other one.
            (Err(fault), _) => Err(fault),
            (Ok(_), Err(fault)) => Err(fault),
            (Ok(flow), Ok(_)) => Ok(flow),
        }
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
            Variable::Field(..) | Variable::Static(..) => {
                return self.write(variable, value.unwrap_or(Value::Null));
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
                let matches = self.with_args(&[value], |this, _| is_case(this, value, subject));
                if matches.map_err(at(case_span))? {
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

/// Whether a fault is something that this implementation cannot do, which no
/// `catch` or `finally` hides.
pub(crate) fn is_unsupported(fault: &Fault) -> bool {
    match fault {
        Fault::Unsupported(_) => true,
        Fault::Located(diagnostic) => matches!(diagnostic.kind(), Kind::Unsupported { .. }),
        _ => false,
    }
}

/// The value that a `return` or `throw` still needs after `finally`.
fn pending(outcome: &Result<Flow>) -> Option<Value> {
    match outcome {
        Ok(Flow::Return(value, _)) => Some(*value),
        Err(fault) => match **fault {
            Fault::Thrown(value, _) => Some(value),
            _ => None,
        },
        _ => None,
    }
}

/// The items that a `for` loop goes through.
enum Iter {
    Value(Cursor),
    Range(RangeItems),
}
