use std::cmp::Ordering;

use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_runtime::{
    Class, Fault, Value, binary, bit_not, cast, compare, convert_as, equal, is_in, missing_method,
    missing_variable, negate, plus_sign, step, to_double,
};
use rustgroovy_sema::hir::{Comparison, Expr, ExprKind, Range, Variable};
use rustgroovy_stdlib::{call_method, get_property, set_property, slice};

use crate::{Interpreter, Result, at, default_value};

impl Interpreter<'_> {
    /// Evaluates an expression.
    ///
    /// Evaluating can collect garbage. Values that are needed afterwards must
    /// be on the stack, see [`pair`](Self::pair).
    pub(crate) fn eval(&mut self, expr: &Expr) -> Result<Value> {
        let span = expr.span;
        Ok(match &expr.kind {
            ExprKind::Null => Value::Null,
            ExprKind::Boolean(value) => Value::Boolean(*value),
            ExprKind::Integer(value) => Value::Integer(*value),
            ExprKind::Long(value) => Value::Long(*value),
            ExprKind::Float(value) => Value::Float(*value),
            ExprKind::Double(value) => Value::Double(*value),
            ExprKind::Constant(index) => self.constants[*index],
            ExprKind::Class(class) => Value::Class(*class),
            ExprKind::Read(variable) => self.read(*variable, span)?,
            ExprKind::Operate(op, left, right) => {
                let (left, right) = self.pair(left, right)?;
                binary(&mut self.heap, *op, left, right).map_err(at(span))?
            }
            ExprKind::Compare {
                op,
                left,
                right,
                primitive,
            } => {
                let (left, right) = self.pair(left, right)?;
                self.compare(*op, left, right, *primitive, span)?
            }
            ExprKind::Call {
                name,
                functions,
                args,
            } => {
                let top = self.stack.len();
                self.push_all(args)?;
                let result = self.call(name, functions, args, span)?;
                self.stack.truncate(top);
                result
            }
            ExprKind::Assign(variable, value) => {
                let value = self.eval(value)?;
                self.write(*variable, value, span)?;
                value
            }
            ExprKind::Update(variable, op, value) => {
                let old = self.read(*variable, span)?;
                let value = self.eval_keeping(old, value)?;
                let new = binary(&mut self.heap, *op, old, value).map_err(at(span))?;
                self.write(*variable, new, span)?;
                new
            }
            ExprKind::Step {
                variable,
                prefix,
                increment,
            } => {
                let old = self.read(*variable, span)?;
                let new = step(&mut self.heap, old, *increment).map_err(at(span))?;
                self.write(*variable, new, span)?;
                if *prefix { new } else { old }
            }
            ExprKind::And(left, right) => {
                Value::Boolean(self.condition(left)? && self.condition(right)?)
            }
            ExprKind::Or(left, right) => {
                Value::Boolean(self.condition(left)? || self.condition(right)?)
            }
            ExprKind::Not(value) => Value::Boolean(!self.condition(value)?),
            ExprKind::Ternary(condition, then, otherwise) => {
                let branch = if self.condition(condition)? {
                    then
                } else {
                    otherwise
                };
                self.eval(branch)?
            }
            _ => self.eval_rare(expr)?,
        })
    }

    /// The other half of [`eval`](Self::eval), so that the first half needs
    /// less stack.
    #[inline(never)]
    fn eval_rare(&mut self, expr: &Expr) -> Result<Value> {
        let span = expr.span;
        Ok(match &expr.kind {
            ExprKind::Declare(Variable::Local(slot, class), value) => {
                let value = match value {
                    Some(value) => {
                        let value = self.eval(value)?;
                        cast(&mut self.heap, value, *class).map_err(at(span))?
                    }
                    None => default_value(*class),
                };
                self.stack[self.base + slot] = value;
                value
            }
            ExprKind::GString { texts, values } => {
                let top = self.stack.len();
                self.push_all(values)?;
                let values = self.stack.split_off(top);
                self.heap.gstring(texts.clone(), values)
            }
            ExprKind::Elvis(value, otherwise) => {
                let value = self.eval(value)?;
                if value.is_true(&self.heap) {
                    value
                } else {
                    self.eval(otherwise)?
                }
            }
            ExprKind::CallMethod {
                object,
                name,
                args,
                safe,
            } => {
                let object = self.eval(object)?;
                if *safe && object == Value::Null {
                    return Ok(Value::Null);
                }
                let top = self.stack.len();
                self.stack.push(object);
                self.push_all(args)?;
                let args = &self.stack[top + 1..];
                let result = if name == "putAt" {
                    self.put_at(object, args)
                } else {
                    call_method(&mut self.heap, object, name, args)
                };
                let result = result.map_err(at(span))?;
                self.stack.truncate(top);
                result
            }
            ExprKind::Property { object, name, safe } => {
                let object = self.eval(object)?;
                if *safe && object == Value::Null {
                    return Ok(Value::Null);
                }
                get_property(&mut self.heap, object, name).map_err(at(span))?
            }
            ExprKind::SetProperty {
                object,
                name,
                value,
            } => {
                let object = self.eval(object)?;
                self.eval_keeping(object, value)?;
                return Err(at(span)(set_property(&self.heap, object, name)));
            }
            ExprKind::Index(object, index) => {
                let (object, index) = self.pair(object, index)?;
                self.index(object, index).map_err(at(span))?
            }
            ExprKind::Slice(object, range) => {
                let object = self.eval(object)?;
                let top = self.stack.len();
                self.stack.push(object);
                let (from, to) = self.bounds(range)?;
                self.stack.truncate(top);
                let exclude = (range.exclude_from, range.exclude_to);
                match (whole(from), whole(to)) {
                    (Some(from), Some(to)) if object.is_text(&self.heap) => {
                        let text = object.to_text(&self.heap);
                        slice(&mut self.heap, &text, (from, to), exclude).map_err(at(span))?
                    }
                    _ if object == Value::Null => {
                        let message = "Cannot invoke method getAt() on null object";
                        return Err(at(span)(Fault::null_pointer(message)));
                    }
                    _ => {
                        let feature = "this kind of range as an index";
                        return Err(Box::new(Diagnostic::unsupported(feature, span)));
                    }
                }
            }
            ExprKind::In(value, container) => {
                let (value, container) = self.pair(value, container)?;
                Value::Boolean(is_in(&self.heap, value, container))
            }
            ExprKind::Negate(value) => {
                let value = self.eval(value)?;
                if value == Value::Null {
                    return Err(at(span)(Fault::unsupported("`-null`")));
                }
                negate(&mut self.heap, value).map_err(at(span))?
            }
            ExprKind::PlusSign(value) => {
                let value = self.eval(value)?;
                plus_sign(&self.heap, value).map_err(at(span))?
            }
            ExprKind::BitNot(value) => {
                let value = self.eval(value)?;
                bit_not(&mut self.heap, value).map_err(at(span))?
            }
            ExprKind::Cast(class, value) | ExprKind::Widen(class, value) => {
                let value = self.eval(value)?;
                cast(&mut self.heap, value, *class).map_err(at(span))?
            }
            ExprKind::As(class, value) => {
                let value = self.eval(value)?;
                convert_as(&mut self.heap, value, *class).map_err(at(span))?
            }
            ExprKind::Unbox { class, value, name } => {
                let value = self.eval(value)?;
                if matches!(value, Value::Null) {
                    return Err(at(span)(null_unboxed(*class, name.as_deref())));
                }
                value
            }
            ExprKind::InstanceOf(class, value) => {
                let from = self.eval(value)?.class(&self.heap);
                Value::Boolean(from.is_some_and(|from| from.extends(*class)))
            }
            _ => unreachable!("`eval` handles the rest"),
        })
    }

    /// Evaluates an expression as a condition.
    pub(crate) fn condition(&mut self, expr: &Expr) -> Result<bool> {
        Ok(match self.eval(expr)? {
            Value::Boolean(value) => value,
            value => value.is_true(&self.heap),
        })
    }

    /// Evaluates two expressions from left to right.
    fn pair(&mut self, left: &Expr, right: &Expr) -> Result<(Value, Value)> {
        let left = self.eval(left)?;
        let right = self.eval_keeping(left, right)?;
        Ok((left, right))
    }

    /// Evaluates an expression while `value` is still in use.
    fn eval_keeping(&mut self, value: Value, expr: &Expr) -> Result<Value> {
        if !matches!(value, Value::Object(_)) {
            return self.eval(expr);
        }
        self.stack.push(value);
        let result = self.eval(expr)?;
        self.stack.pop();
        Ok(result)
    }

    /// Evaluates expressions and puts the values on the stack.
    fn push_all(&mut self, exprs: &[Expr]) -> Result<()> {
        for expr in exprs {
            let value = self.eval(expr)?;
            self.stack.push(value);
        }
        Ok(())
    }

    /// Evaluates the bounds of a range.
    pub(crate) fn bounds(&mut self, range: &Range) -> Result<(Value, Value)> {
        self.pair(&range.from, &range.to)
    }

    fn read(&self, variable: Variable, span: Span) -> Result<Value> {
        match variable {
            Variable::Local(slot, _) => Ok(self.stack[self.base + slot]),
            Variable::Global(index) => self.globals[index].ok_or_else(|| {
                let name = &self.program.globals[index];
                at(span)(missing_variable(&self.options.class, name))
            }),
        }
    }

    fn write(&mut self, variable: Variable, value: Value, span: Span) -> Result<()> {
        match variable {
            Variable::Local(slot, class) => {
                let value = match class {
                    Class::Object => value,
                    _ => cast(&mut self.heap, value, class).map_err(at(span))?,
                };
                self.stack[self.base + slot] = value;
            }
            Variable::Global(index) => self.globals[index] = Some(value),
        }
        Ok(())
    }

    /// `object[index]`
    fn index(&mut self, object: Value, index: Value) -> rustgroovy_runtime::Result<Value> {
        if let Some(name) = index.as_string(&self.heap) {
            let name = name.to_output();
            return get_property(&mut self.heap, object, &name);
        }
        call_method(&mut self.heap, object, "getAt", &[index])
    }

    /// `object[index] = value`, where `args` are the index and the value.
    fn put_at(&self, object: Value, args: &[Value]) -> rustgroovy_runtime::Result<Value> {
        Err(
            match args.first().and_then(|name| name.as_string(&self.heap)) {
                Some(name) => set_property(&self.heap, object, &name.to_output()),
                None => missing_method(&self.heap, object, "putAt", args),
            },
        )
    }

    fn compare(
        &mut self,
        op: Comparison,
        left: Value,
        right: Value,
        primitive: bool,
        span: Span,
    ) -> Result<Value> {
        if primitive && op != Comparison::Order {
            let left = to_double(&self.heap, left).unwrap_or(f64::NAN);
            let right = to_double(&self.heap, right).unwrap_or(f64::NAN);
            return Ok(Value::Boolean(compare_doubles(op, left, right)));
        }
        if matches!(op, Comparison::Equal | Comparison::NotEqual) {
            let equal = equal(&self.heap, left, right);
            return Ok(Value::Boolean(equal == (op == Comparison::Equal)));
        }
        if op != Comparison::Order {
            let both = match (left, right) {
                (Value::Float(left), Value::Float(right)) => Some((left.into(), right.into())),
                (Value::Double(left), Value::Double(right)) => Some((left, right)),
                _ => None,
            };
            if let Some((left, right)) = both {
                return Ok(Value::Boolean(compare_doubles(op, left, right)));
            }
        }
        let order = match (left, right) {
            (Value::Integer(left), Value::Integer(right)) => left.cmp(&right) as i32,
            _ => compare(&self.heap, left, right).map_err(at(span))?,
        };
        let ordering = order.cmp(&0);
        Ok(Value::Boolean(match op {
            Comparison::Less => ordering == Ordering::Less,
            Comparison::LessEqual => ordering != Ordering::Greater,
            Comparison::Greater => ordering == Ordering::Greater,
            Comparison::GreaterEqual => ordering != Ordering::Less,
            _ => return Ok(Value::Integer(order)),
        }))
    }
}

/// The value of a number that can be the bound of an index.
fn whole(value: Value) -> Option<i32> {
    match value {
        Value::Byte(n) => Some(n.into()),
        Value::Short(n) => Some(n.into()),
        Value::Integer(n) => Some(n),
        Value::Long(n) => n.try_into().ok(),
        _ => None,
    }
}

/// Compares like Java does with primitive types.
fn compare_doubles(op: Comparison, left: f64, right: f64) -> bool {
    match op {
        Comparison::Equal => left == right,
        Comparison::NotEqual => left != right,
        Comparison::Less => left < right,
        Comparison::LessEqual => left <= right,
        Comparison::Greater => left > right,
        Comparison::GreaterEqual | Comparison::Order => left >= right,
    }
}

/// The exception for null as a primitive type.
fn null_unboxed(class: Class, name: Option<&str>) -> Box<Fault> {
    let Some(name) = name else {
        return Fault::unsupported("null as the value of this expression");
    };
    let boxed = class.boxed().name();
    let method = format!("{boxed}.{}Value()", class.name());
    Fault::null_pointer(format!(
        "Cannot invoke \"{method}\" because \"{name}\" is null"
    ))
}
