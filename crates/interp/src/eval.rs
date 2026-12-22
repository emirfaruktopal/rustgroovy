use std::cmp::Ordering;

use rustgroovy_ast::Access;
use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_runtime::{
    Class, Closure, ClosureKind, Fault, Host, Object, Operator, Table, Value, binary, bit_not,
    cast, compare, convert_as, entry_value, equal, is_in, is_true, items_of, map_put,
    method_params, negate, new_range, plus_sign, step, to_double, to_text,
};
use rustgroovy_sema::hir::{self, Comparison, Expr, ExprKind, Place, Range};
use rustgroovy_stdlib::{
    call_method, get_at, immutable_copy, matches, method_closure, new_matcher, put_at,
};

use crate::{Interpreter, Result, at};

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
            ExprKind::Constant(index) => self.state.constants[*index],
            ExprKind::Class(class) => Value::Class(*class),
            ExprKind::Read(variable) => self.read(*variable).map_err(at(span))?,
            ExprKind::Operate(op, left, right) => {
                let (left, right) = self.pair(left, right)?;
                self.operate(*op, left, right).map_err(at(span))?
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
                let result = self
                    .call_name(name, functions, args, top)
                    .map_err(at(span))?;
                self.stack.truncate(top);
                result
            }
            ExprKind::Assign(variable, value) => {
                let value = self.eval(value)?;
                self.write(*variable, value).map_err(at(span))?;
                value
            }
            ExprKind::Update(variable, op, value) => {
                let old = self.read(*variable).map_err(at(span))?;
                let value = self.eval_keeping(old, value)?;
                let new = self.operate(*op, old, value).map_err(at(span))?;
                self.write(*variable, new).map_err(at(span))?;
                new
            }
            ExprKind::Step {
                variable,
                prefix,
                increment,
            } => {
                let old = self.read(*variable).map_err(at(span))?;
                let new = step(self, old, *increment).map_err(at(span))?;
                self.write(*variable, new).map_err(at(span))?;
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
            ExprKind::Record(column, value) => {
                let value = self.eval(value)?;
                self.records.push((*column, value));
                value
            }
            ExprKind::Declare(variable, value) => {
                let value = match value {
                    Some(value) => Some(self.eval(value)?),
                    None => None,
                };
                self.declare_variable(*variable, value).map_err(at(span))?;
                self.read(*variable).map_err(at(span))?
            }
            ExprKind::GString { texts, values } => {
                let top = self.stack.len();
                self.push_all(values)?;
                let values = self.stack.split_off(top);
                self.state.heap.gstring(texts.clone(), values)
            }
            ExprKind::Elvis(value, otherwise) => {
                let value = self.eval(value)?;
                let holds = self.with_args(&[value], |this, _| is_true(this, value));
                if holds.map_err(at(span))? {
                    value
                } else {
                    self.eval(otherwise)?
                }
            }
            ExprKind::CallMethod {
                object,
                name,
                args,
                access,
            } => {
                let object = self.eval(object)?;
                if *access != Access::Plain && object == Value::Null {
                    return Ok(Value::Null);
                }
                let top = self.stack.len();
                self.stack.push(object);
                self.push_all(args)?;
                let result = match access {
                    Access::Spread => {
                        let args = self.args(top + 1);
                        self.spread(object, |this, item| this.invoke(item, name, &args))
                    }
                    _ => self.call_value(object, name, top + 1),
                };
                let result = result.map_err(at(span))?;
                self.stack.truncate(top);
                result
            }
            ExprKind::CallFunctional(call) => self.call_functional(call, span)?,
            ExprKind::Computed(member) => self.computed(member, span)?,
            ExprKind::SetComputed {
                object,
                name,
                value,
                safe,
            } => {
                let top = self.stack.len();
                let value = self.eval(value)?;
                self.stack.push(value);
                let object = self.eval(object)?;
                self.stack.push(object);
                let name = self.member_name(name)?;
                if !*safe || object != Value::Null {
                    self.check_receiver(object).map_err(at(span))?;
                    self.write_property(object, &name, value)
                        .map_err(at(span))?;
                }
                self.stack.truncate(top);
                value
            }
            ExprKind::Property {
                object,
                name,
                access,
            } => {
                let object = self.eval(object)?;
                if *access != Access::Plain && object == Value::Null {
                    return Ok(Value::Null);
                }
                let top = self.stack.len();
                self.stack.push(object);
                let result = match access {
                    Access::Spread => {
                        self.spread(object, |this, item| this.read_property(item, name))
                    }
                    _ => self.read_property(object, name),
                };
                self.stack.truncate(top);
                result.map_err(at(span))?
            }
            ExprKind::SetProperty {
                object,
                name,
                value,
                safe,
            } => {
                let top = self.stack.len();
                let value = self.eval(value)?;
                self.stack.push(value);
                let object = self.eval(object)?;
                if !*safe || object != Value::Null {
                    self.stack.push(object);
                    self.write_property(object, name, value).map_err(at(span))?;
                }
                self.stack.truncate(top);
                value
            }
            ExprKind::Index {
                object,
                index,
                safe,
            } => {
                let top = self.stack.len();
                let object = self.eval(object)?;
                if *safe && object == Value::Null {
                    return Ok(Value::Null);
                }
                self.stack.push(object);
                let index = self.eval(index)?;
                self.stack.push(index);
                let result = self.get_index(object, index).map_err(at(span))?;
                self.stack.truncate(top);
                result
            }
            ExprKind::SetIndex {
                object,
                index,
                value,
                safe,
            } => {
                let top = self.stack.len();
                for expr in [object, index, value] {
                    let value = self.eval(expr)?;
                    self.stack.push(value);
                }
                let [object, index, value] = self.stack[top..] else {
                    unreachable!("three values were pushed")
                };
                if !*safe || object != Value::Null {
                    self.put_index(object, index, value).map_err(at(span))?;
                }
                self.stack.truncate(top);
                value
            }
            ExprKind::UpdatePlace(place, op, value) => {
                let top = self.stack.len();
                let (object, old) = self.open_place(place, span)?;
                let value = self.eval(value)?;
                self.stack.push(value);
                let new = self.operate(*op, old, value).map_err(at(span))?;
                self.write_place(place, object, top, new, span)?;
                new
            }
            ExprKind::StepPlace {
                place,
                prefix,
                increment,
            } => {
                let top = self.stack.len();
                let (object, old) = self.open_place(place, span)?;
                let new = step(self, old, *increment).map_err(at(span))?;
                self.write_place(place, object, top, new, span)?;
                if *prefix { new } else { old }
            }
            ExprKind::List(items) => {
                let top = self.stack.len();
                self.push_all(items)?;
                let items = self.stack.split_off(top);
                self.state.heap.list(items)
            }
            ExprKind::Map(entries) => self.map(entries)?,
            ExprKind::Range(range) => {
                let top = self.stack.len();
                let (from, to) = self.bounds(range)?;
                self.stack.extend([from, to]);
                let exclude = (range.exclude_from, range.exclude_to);
                let result = new_range(self, from, to, exclude).map_err(at(span))?;
                self.stack.truncate(top);
                result
            }
            ExprKind::Closure(index) => self.closure(*index),
            ExprKind::This => self.this,
            ExprKind::Outer(class) => self.outer_object(*class).map_err(at(span))?,
            ExprKind::SuperProperty(name) => self.super_property(name).map_err(at(span))?,
            ExprKind::CallSuper(name, args) => {
                let top = self.stack.len();
                self.push_all(args)?;
                let result = self.call_super(name, top).map_err(at(span))?;
                self.stack.truncate(top);
                result
            }
            ExprKind::Attribute {
                object,
                name,
                access,
            } => {
                let object = self.eval(object)?;
                if *access != Access::Plain && object == Value::Null {
                    return Ok(Value::Null);
                }
                if *access == Access::Spread {
                    return Err(at(span)(Fault::unsupported("`*.@`")));
                }
                self.attribute(object, name).map_err(at(span))?
            }
            ExprKind::SetAttribute {
                object,
                name,
                value,
            } => {
                let top = self.stack.len();
                let value = self.eval(value)?;
                self.stack.push(value);
                let object = self.eval(object)?;
                self.stack.push(object);
                self.set_attribute(object, name, value).map_err(at(span))?;
                self.stack.truncate(top);
                value
            }
            ExprKind::New {
                class,
                args,
                outer,
                constant,
            } => {
                let top = self.stack.len();
                let outer = match outer {
                    Some(outer) => Some(self.eval(outer)?),
                    None => None,
                };
                self.stack.extend(outer);
                let constant = constant.as_ref().map(|(name, ordinal)| {
                    let name = self.state.heap.string(name.as_str());
                    self.stack.push(name);
                    (name, *ordinal)
                });
                let start = self.stack.len();
                self.push_all(args)?;
                let result = self.construct(*class, start, outer, constant);
                let result = result.map_err(at(span))?;
                self.stack.truncate(top);
                result
            }
            ExprKind::CallConstructor { is_super, args } => {
                let top = self.stack.len();
                self.push_all(args)?;
                self.call_constructor(*is_super, top).map_err(at(span))?;
                self.stack.truncate(top);
                Value::Null
            }
            ExprKind::ThisClosure => self.closure,
            ExprKind::MethodPointer(object, name) => {
                let object = self.eval(object)?;
                if object == Value::Null {
                    let message =
                        format!("Cannot access method pointer for '{name}' on null object");
                    return Err(at(span)(Fault::null_pointer(message)));
                }
                let functions = self.program.functions.iter();
                let own =
                    functions.filter(|function| object == Value::Script && function.name == *name);
                let own = own.map(|function| function.params.len()).max();
                let params = own.unwrap_or(0);
                let params = params.max(method_params(&self.state.heap, object, name));
                method_closure(self, object, name, params)
            }
            ExprKind::Find(text, regex) => {
                let (text, regex) = self.pair(text, regex)?;
                self.with_both(text, regex, new_matcher).map_err(at(span))?
            }
            ExprKind::Match(text, regex) => {
                let (text, regex) = self.pair(text, regex)?;
                Value::Boolean(self.with_both(text, regex, matches).map_err(at(span))?)
            }
            ExprKind::In(value, container) => {
                let (value, container) = self.pair(value, container)?;
                let found = self.with_both(value, container, is_in);
                Value::Boolean(found.map_err(at(span))?)
            }
            ExprKind::Negate(value) => {
                let value = self.eval(value)?;
                if value == Value::Null {
                    return Err(at(span)(Fault::unsupported("`-null`")));
                }
                self.sign(value, "negative", negate).map_err(at(span))?
            }
            ExprKind::PlusSign(value) => {
                let value = self.eval(value)?;
                self.sign(value, "positive", plus_sign).map_err(at(span))?
            }
            ExprKind::BitNot(value) => {
                let value = self.eval(value)?;
                self.sign(value, "bitwiseNegate", bit_not)
                    .map_err(at(span))?
            }
            ExprKind::Cast(class, value) | ExprKind::Widen(class, value) => {
                let value = self.eval(value)?;
                let result = self.with_args(&[value], |this, _| cast(this, value, *class));
                result.map_err(at(span))?
            }
            ExprKind::ImmutableCopy(value) => {
                let value = self.eval(value)?;
                immutable_copy(self, value).map_err(at(span))?
            }
            ExprKind::As(class, value) => {
                let value = self.eval(value)?;
                let result = self.with_args(&[value], |this, _| convert_as(this, value, *class));
                result.map_err(at(span))?
            }
            ExprKind::Unbox { class, value, name } => {
                let value = self.eval(value)?;
                if matches!(value, Value::Null) {
                    return Err(at(span)(null_unboxed(*class, name.as_deref())));
                }
                value
            }
            ExprKind::InstanceOf(class, value) => {
                let from = self.eval(value)?.class(&self.state.heap);
                Value::Boolean(from.is_some_and(|from| from.extends(*class)))
            }
            _ => unreachable!("`eval` handles the rest"),
        })
    }

    /// Evaluates an expression as a condition.
    pub(crate) fn condition(&mut self, expr: &Expr) -> Result<bool> {
        Ok(match self.eval(expr)? {
            Value::Boolean(value) => value,
            value => is_true(self, value).map_err(at(expr.span))?,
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
    pub(crate) fn push_all(&mut self, exprs: &[Expr]) -> Result<()> {
        for expr in exprs {
            if let ExprKind::Spread(list) = &expr.kind {
                let list = self.eval(list)?;
                let items = self.spread_items(list).map_err(at(expr.span))?;
                self.stack.extend(items);
                continue;
            }
            let value = self.eval(expr)?;
            self.stack.push(value);
        }
        Ok(())
    }

    /// Evaluates the bounds of a range.
    pub(crate) fn bounds(&mut self, range: &Range) -> Result<(Value, Value)> {
        self.pair(&range.from, &range.to)
    }

    /// The items of `*value`.
    fn spread_items(&mut self, value: Value) -> rustgroovy_runtime::Result<Vec<Value>> {
        let heap = &self.state.heap;
        if value == Value::Null {
            return Ok(vec![Value::Null]);
        }
        if value.is(heap, Class::Collection) || value.is(heap, Class::ObjectArray) {
            return items_of(self, value);
        }
        let class = rustgroovy_runtime::class_name(self, value);
        let is_map = value.is(heap, Class::Map);
        let text = rustgroovy_runtime::to_java_text(self, value)?.to_output();
        let mut message = format!("Cannot spread the type {class} with value {text}");
        if is_map {
            message += ", did you mean to use the spread-map operator instead?";
        }
        Err(Fault::illegal_argument(message))
    }

    /// Calls something for every item of a value that is on the stack.
    pub(crate) fn spread(
        &mut self,
        value: Value,
        mut call: impl FnMut(&mut Self, Value) -> rustgroovy_runtime::Result<Value>,
    ) -> rustgroovy_runtime::Result<Value> {
        let kept = self.kept.len();
        let items = items_of(self, value)?;
        let list = self.state.heap.list(Vec::new());
        self.keep(list);
        for item in &items {
            self.keep(*item);
        }
        for item in items {
            let result = match item {
                Value::Null => Value::Null,
                _ => call(self, item)?,
            };
            self.state.heap.push(list, result);
        }
        self.kept.truncate(kept);
        Ok(list)
    }

    /// `left op right`
    #[inline(always)]
    pub(crate) fn operate(
        &mut self,
        op: Operator,
        left: Value,
        right: Value,
    ) -> rustgroovy_runtime::Result<Value> {
        let is_simple = |value| {
            matches!(
                self.state.heap.object(value),
                None | Some(
                    Object::String(_)
                        | Object::GString(_)
                        | Object::BigInteger(_)
                        | Object::BigDecimal(_)
                )
            )
        };
        let is_pattern = |value| matches!(self.state.heap.object(value), Some(Object::Pattern(_)));
        // Its text can come from code of the script.
        let is_gstring = |value| matches!(self.state.heap.object(value), Some(Object::GString(_)));
        if is_simple(left) && !is_pattern(right) {
            if is_gstring(left) || is_gstring(right) {
                return self.with_args(&[left, right], |this, _| binary(this, op, left, right));
            }
            return binary(self, op, left, right);
        }
        if self.own_class(left).is_some() {
            return self.with_args(&[left, right], |this, start| {
                this.call_value(left, op.method(), start + 1)
            });
        }
        self.with_args(&[left, right], |this, _| {
            call_method(this, left, op.method(), &[right])
        })
    }

    /// An operator in front of a value. Collections have a method for it.
    fn sign(
        &mut self,
        value: Value,
        method: &str,
        apply: impl FnOnce(&mut dyn Host, Value) -> rustgroovy_runtime::Result<Value>,
    ) -> rustgroovy_runtime::Result<Value> {
        let heap = &self.state.heap;
        if self.own_class(value).is_some() {
            return self.invoke(value, method, &[]);
        }
        if matches!(value.class(heap), Some(Class::ArrayList | Class::BitSet)) {
            return self.with_args(&[value], |this, _| call_method(this, value, method, &[]));
        }
        apply(self, value)
    }

    /// `object."$name"` or `object."$name"(args)`
    #[inline(never)]
    fn computed(&mut self, member: &hir::Computed, span: Span) -> Result<Value> {
        let top = self.stack.len();
        let object = match &member.object {
            Some(object) => self.eval(object)?,
            None => Value::Null,
        };
        self.stack.push(object);
        let name = self.member_name(&member.name)?;
        self.push_all(member.args.as_deref().unwrap_or_default())?;
        let is_skipped = member.access != Access::Plain && object == Value::Null;
        let result = match (&member.args, member.access) {
            _ if is_skipped => Ok(Value::Null),
            (Some(args), _) if member.object.is_none() => {
                self.call_computed_name(&name, args, top + 1)
            }
            (Some(_), Access::Spread) => {
                let args = self.args(top + 1);
                self.spread(object, |this, item| this.invoke(item, &name, &args))
            }
            (Some(_), _) => self.call_value(object, &name, top + 1),
            (None, Access::Spread) => {
                self.spread(object, |this, item| this.read_property(item, &name))
            }
            (None, _) => self
                .check_receiver(object)
                .and_then(|()| self.read_property(object, &name)),
        };
        self.stack.truncate(top);
        result.map_err(at(span))
    }

    fn member_name(&mut self, name: &Expr) -> Result<String> {
        let value = self.eval(name)?;
        if value == Value::Null {
            let feature = "null as the name of a member";
            return Err(at(name.span)(Fault::unsupported(feature)));
        }
        let text = to_text(self, value).map_err(at(name.span))?;
        Ok(text.to_output())
    }

    fn check_receiver(&self, object: Value) -> rustgroovy_runtime::Result<()> {
        if object == Value::Null {
            let message = "Cannot invoke \"Object.getClass()\" because \"receiver\" is null";
            return Err(Fault::null_pointer(message.to_owned()));
        }
        Ok(())
    }

    /// Evaluates the parts of a property or item and puts them on the stack
    /// together with its value. Returns the object and the value.
    fn open_place(&mut self, place: &Place, span: Span) -> Result<(Value, Value)> {
        let object = match place {
            Place::Property(object, _) | Place::Computed(object, _) | Place::Index(object, _) => {
                self.eval(object)?
            }
        };
        self.stack.push(object);
        let old = match place {
            Place::Property(_, name) => self.read_property(object, name),
            Place::Computed(_, name) => {
                let name = self.member_name(name)?;
                self.check_receiver(object)
                    .and_then(|()| self.read_property(object, &name))
            }
            Place::Index(_, index) => {
                let index = self.eval(index)?;
                self.stack.push(index);
                self.get_index(object, index)
            }
        };
        let old = old.map_err(at(span))?;
        self.stack.push(old);
        Ok((object, old))
    }

    /// Writes to a place whose parts are on the stack from `top` on, and
    /// removes them.
    fn write_place(
        &mut self,
        place: &Place,
        object: Value,
        top: usize,
        new: Value,
        span: Span,
    ) -> Result<()> {
        self.stack.push(new);
        match place {
            Place::Property(_, name) => self.write_property(object, name, new),
            // Groovy evaluates the name again.
            Place::Computed(_, name) => {
                let name = self.member_name(name)?;
                self.write_property(object, &name, new)
            }
            Place::Index(..) => {
                let index = self.stack[top + 1];
                self.put_index(object, index, new)
            }
        }
        .map_err(at(span))?;
        self.stack.truncate(top);
        Ok(())
    }

    /// `object[index]`
    pub(crate) fn get_index(
        &mut self,
        object: Value,
        index: Value,
    ) -> rustgroovy_runtime::Result<Value> {
        match self.own_class(object) {
            Some(_) => self.invoke(object, "getAt", &[index]),
            None => get_at(self, object, index),
        }
    }

    /// `object[index] = value`
    pub(crate) fn put_index(
        &mut self,
        object: Value,
        index: Value,
        value: Value,
    ) -> rustgroovy_runtime::Result<()> {
        match self.own_class(object) {
            Some(_) => self.invoke(object, "putAt", &[index, value]).map(drop),
            None => put_at(self, object, index, value),
        }
    }

    /// `[a: 1, *: b]`
    fn map(&mut self, entries: &[(Option<Expr>, Expr)]) -> Result<Value> {
        let top = self.stack.len();
        let map = self.state.heap.map(Class::LinkedHashMap, Table::default());
        self.stack.push(map);
        for (key, expr) in entries {
            let Some(key_expr) = key else {
                let other = self.eval(expr)?;
                if !other.is(&self.state.heap, Class::Map) {
                    let feature = "spreading this value in a map";
                    return Err(Box::new(Diagnostic::unsupported(feature, expr.span)).into());
                }
                self.stack.push(other);
                for entry in items_of(self, other).map_err(at(expr.span))? {
                    let Some(Object::Entry(parts)) = self.state.heap.object(entry) else {
                        continue;
                    };
                    let key = parts.key;
                    let value = entry_value(&self.state.heap, entry);
                    map_put(self, map, key, value).map_err(at(expr.span))?;
                }
                self.stack.truncate(top + 1);
                continue;
            };
            let key = self.eval(key_expr)?;
            self.stack.push(key);
            let value = self.eval(expr)?;
            self.stack.push(value);
            map_put(self, map, key, value).map_err(at(key_expr.span))?;
            self.stack.truncate(top + 1);
        }
        self.stack.truncate(top);
        Ok(map)
    }

    /// Creates a closure that shares the variables around it.
    fn closure(&mut self, index: usize) -> Value {
        let code = &self.program.closures[index];
        let captures = code.captures.iter();
        let captured = captures.map(|slot| self.stack[self.base + slot]).collect();
        let owner = match self.closure {
            Value::Null => self.this,
            closure => closure,
        };
        let closure = Closure {
            kind: ClosureKind::Code { index, captured },
            owner,
            this: self.this,
            delegate: owner,
            strategy: 0,
            max_params: code.function.params.len(),
        };
        self.state.heap.allocate(Object::Closure(Box::new(closure)))
    }

    /// Compares two values that nothing else may keep while the script runs.
    #[inline(never)]
    fn with_both<T>(
        &mut self,
        left: Value,
        right: Value,
        work: fn(&mut dyn Host, Value, Value) -> rustgroovy_runtime::Result<T>,
    ) -> rustgroovy_runtime::Result<T> {
        self.with_args(&[left, right], |this, _| work(this, left, right))
    }

    #[inline(always)]
    pub(crate) fn compare(
        &mut self,
        op: Comparison,
        left: Value,
        right: Value,
        primitive: bool,
        span: Span,
    ) -> Result<Value> {
        if primitive && op != Comparison::Order {
            let left = to_double(&self.state.heap, left).unwrap_or(f64::NAN);
            let right = to_double(&self.state.heap, right).unwrap_or(f64::NAN);
            return Ok(Value::Boolean(compare_doubles(op, left, right)));
        }
        if matches!(op, Comparison::Equal | Comparison::NotEqual) {
            let equal = match (left, right) {
                (Value::Integer(left), Value::Integer(right)) => Ok(left == right),
                (Value::Object(_), Value::Object(_)) => self.with_both(left, right, equal),
                _ => equal(self, left, right),
            };
            let equal = equal.map_err(at(span))?;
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
            _ => self.with_both(left, right, compare).map_err(at(span))?,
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
