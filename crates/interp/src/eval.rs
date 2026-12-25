use std::cmp::Ordering;

use rustgroovy_ast::Access;
use rustgroovy_diagnostics::Span;
use rustgroovy_runtime::{
    Array, Class, Closure, ClosureKind, Fault, Host, Object, Operator, Value, binary, bit_not,
    compare, convert_as, entry_value, equal, is_in, items_of, java_equals, map_put, method_params,
    negate, plus_sign, to_double, to_int, to_text,
};
use rustgroovy_sema::hir::{Comparison, Expr, ExprKind};
use rustgroovy_stdlib::{
    call_method, get_at, immutable_copy, matches, method_closure, new_matcher, put_at,
};

use crate::bytecode::{New, Special};
use crate::{Interpreter, Result, at, default_value};

/// How many items `new` creates at most. They take 16 bytes each.
const MAX_ARRAY: i32 = 1 << 27;

impl Interpreter<'_> {
    /// Evaluates an expression that has no instruction of its own. The values
    /// of its parts are in registers. If there is only one, it is `left`.
    #[inline(never)]
    pub(crate) fn apply(
        &mut self,
        expr: &Expr,
        left: Value,
        right: Value,
    ) -> rustgroovy_runtime::Result<Value> {
        let value = left;
        match &expr.kind {
            ExprKind::Cast(class, _) | ExprKind::Widen(class, _) => self.converted(value, *class),
            ExprKind::As(class, _) => convert_as(self, value, *class),
            ExprKind::InstanceOf(class, _) => {
                let from = value.class(&self.state.heap);
                let is_instance = from.map_or(Ok(false), |from| self.is_subclass(from, *class));
                is_instance.map(Value::Boolean)
            }
            ExprKind::Unbox { class, source, .. } => match value {
                Value::Null => Err(null_unboxed(*class, source.as_deref())),
                _ => Ok(value),
            },
            ExprKind::JavaEquals(..) => java_equals(self, left, right).map(Value::Boolean),
            ExprKind::ImmutableCopy(_) => immutable_copy(self, value),
            ExprKind::NewArray(class, _) => self.new_array(value, *class),
            ExprKind::Negate(_) if value == Value::Null => self.refuse("`-null`"),
            ExprKind::Negate(_) => self.sign(value, "negative", negate),
            ExprKind::PlusSign(_) => self.sign(value, "positive", plus_sign),
            ExprKind::BitNot(_) => self.sign(value, "bitwiseNegate", bit_not),
            ExprKind::Find(..) => new_matcher(self, left, right),
            ExprKind::Match(..) => matches(self, left, right).map(Value::Boolean),
            ExprKind::In(..) => is_in(self, left, right).map(Value::Boolean),
            ExprKind::MethodPointer(_, name) => self.method_pointer(value, name),
            ExprKind::Attribute { access, .. } if *access == Access::Spread => self.refuse("`*.@`"),
            ExprKind::Attribute { name, .. } => self.attribute(value, name),
            ExprKind::SetAttribute { name, .. } => {
                self.set_attribute(left, name, right)?;
                Ok(right)
            }
            ExprKind::Outer(class) => self.outer_object(*class),
            ExprKind::SuperProperty(name) => self.super_property(name),
            ExprKind::ThisClosure => Ok(self.closure),
            _ => unreachable!("other expressions have instructions"),
        }
    }

    /// `new Type[size]` with a list of sizes
    fn new_array(&mut self, sizes: Value, class: Class) -> rustgroovy_runtime::Result<Value> {
        let sizes = self.state.heap.items(sizes).unwrap_or_default();
        let sizes: Vec<_> = sizes
            .iter()
            .filter_map(|size| to_int(&self.state.heap, *size))
            .collect();
        if let Some(negative) = sizes.iter().find(|size| **size < 0) {
            let class = "java.lang.NegativeArraySizeException";
            return Err(Fault::exception(class, negative.to_string()));
        }
        let total = sizes
            .iter()
            .try_fold(1i32, |all, size| all.checked_mul((*size).max(1)));
        if total.is_none_or(|total| total > MAX_ARRAY) {
            return self.refuse("arrays of this size");
        }
        Ok(self.filled(class, &sizes))
    }

    fn filled(&mut self, class: Class, sizes: &[i32]) -> Value {
        let element = class.element().unwrap_or(Class::Object);
        let items = match sizes {
            [] => return Value::Null,
            [size] => vec![default_value(element); *size as usize],
            [size, inner @ ..] => {
                let mut items = Vec::new();
                for _ in 0..*size {
                    items.push(self.filled(element, inner));
                }
                items
            }
        };
        self.state
            .heap
            .allocate(Object::Array(Array { class, items }))
    }

    /// `object.&name`
    fn method_pointer(&mut self, object: Value, name: &str) -> rustgroovy_runtime::Result<Value> {
        if object == Value::Null {
            let message = format!("Cannot access method pointer for '{name}' on null object");
            return Err(Fault::null_pointer(message));
        }
        let functions = self.program.functions.iter();
        let own = functions.filter(|function| object == Value::Script && function.name == name);
        let own = own.map(|function| function.params.len()).max();
        let params = own.unwrap_or(0);
        let params = params.max(method_params(&self.state.heap, object, name));
        Ok(method_closure(self, object, name, params))
    }

    /// Runs a [`Special`] call, whose registers start at `from`.
    #[inline(never)]
    pub(crate) fn call_special(&mut self, call: &Special, from: usize) -> Result<Value> {
        let top = self.stack.len();
        let first = from + call.head;
        self.stack.extend_from_within(from..first);
        let start = self.stack.len();
        if call.is_spread {
            let Some(Object::List(list)) = self.state.heap.object(self.stack[first]) else {
                unreachable!("spread arguments are in a list")
            };
            self.stack.extend_from_slice(&list.items);
        } else {
            self.stack.extend_from_within(first..first + call.args);
        }
        self.with_casts(&call.casts, start, |this| {
            this.run_special(call, top, start)
        })
    }

    fn run_special(&mut self, call: &Special, top: usize, start: usize) -> Result<Value> {
        match &call.expr.kind {
            ExprKind::Call {
                name, functions, ..
            } => self.call_name(name, functions, start),
            ExprKind::CallMethod { name, access, .. } => {
                self.call_on(self.stack[top], name, *access, start)
            }
            ExprKind::CallSuper(name, _) => self.call_super(name, start),
            ExprKind::CallConstructor { is_super, .. } => {
                self.call_constructor(*is_super, start)?;
                Ok(Value::Null)
            }
            ExprKind::New {
                class,
                outer,
                constant,
                ..
            } => {
                let new = New {
                    class: *class,
                    args: self.stack.len() - start,
                    has_outer: outer.is_some(),
                    constant: constant.as_ref(),
                };
                self.create(&new, top)
            }
            ExprKind::CallFunctional(call) => {
                self.drop_casts(start);
                self.call_functional(self.stack[top], &call.name, &call.params, start)
            }
            ExprKind::Computed(member) => {
                let name = self.name_of(self.stack[top + 1]);
                match (&member.object, &member.args) {
                    (None, Some(_)) => self.call_computed_name(&name, start),
                    _ => self.call_on(self.stack[top], &name, member.access, start),
                }
            }
            _ => unreachable!("other expressions are not special calls"),
        }
    }

    fn call_on(
        &mut self,
        object: Value,
        name: &str,
        access: Access,
        start: usize,
    ) -> Result<Value> {
        if access != Access::Spread {
            return self.call_value(object, name, start);
        }
        let args = self.args(start);
        // Groovy forgets the casts after the first call.
        let mut from = Some(start);
        self.spread(object, |this, item| {
            this.with_args(&args, |this, start| {
                if let Some(from) = from.take() {
                    this.copy_casts(from, start);
                }
                this.call_value(item, name, start)
            })
        })
    }

    /// Adds the items of `*value` to a list.
    #[inline(never)]
    pub(crate) fn append_all(&mut self, list: Value, value: Value) -> Result<()> {
        for item in self.spread_items(value)? {
            self.state.heap.push(list, item);
        }
        Ok(())
    }

    /// Adds the entries of `*: other` to a map.
    #[inline(never)]
    pub(crate) fn put_all(&mut self, map: Value, other: Value) -> Result<()> {
        if !other.is(&self.state.heap, Class::Map) {
            return self.refuse("spreading this value in a map");
        }
        for entry in items_of(self, other)? {
            let Some(Object::Entry(parts)) = self.state.heap.object(entry) else {
                continue;
            };
            let key = parts.key;
            let value = entry_value(&self.state.heap, entry);
            map_put(self, map, key, value)?;
        }
        Ok(())
    }

    /// The text of a value as a value.
    #[inline(never)]
    pub(crate) fn text_of(&mut self, value: Value, is_name: bool) -> Result<Value> {
        if is_name && value == Value::Null {
            return self.refuse("null as the name of a member");
        }
        let text = to_text(self, value)?;
        Ok(self.state.heap.string(text))
    }

    /// The text in the register of a name.
    pub(crate) fn name_of(&self, name: Value) -> String {
        match self.state.heap.object(name) {
            Some(Object::String(text)) => text.to_output(),
            _ => unreachable!("names are strings"),
        }
    }

    /// `object."$name"`
    #[inline(never)]
    pub(crate) fn get_named(&mut self, object: Value, name: Value, each: bool) -> Result<Value> {
        let name = self.name_of(name);
        if each {
            return self.spread(object, |this, item| this.read_property(item, &name));
        }
        self.check_receiver(object)?;
        self.read_property(object, &name)
    }

    /// `object."$name" = value`
    #[inline(never)]
    pub(crate) fn set_named(&mut self, object: Value, name: Value, value: Value) -> Result<()> {
        let name = self.name_of(name);
        self.check_receiver(object)?;
        self.write_property(object, &name, value)
    }

    /// The items of `*value`.
    fn spread_items(&mut self, value: Value) -> rustgroovy_runtime::Result<Vec<Value>> {
        let heap = &self.state.heap;
        if value == Value::Null {
            return Ok(vec![Value::Null]);
        }
        if value.is(heap, Class::Collection) || value.is_array(heap) {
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
    #[inline(never)]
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
        if self.own_class(left).is_some() || self.java_class(left).is_some() {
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
        if self.own_class(value).is_some() || self.java_class(value).is_some() {
            return self.invoke(value, method, &[]);
        }
        if matches!(value.class(heap), Some(Class::ArrayList | Class::BitSet)) {
            return call_method(self, value, method, &[]);
        }
        apply(self, value)
    }

    fn check_receiver(&self, object: Value) -> rustgroovy_runtime::Result<()> {
        if object == Value::Null {
            let message = "Cannot invoke \"Object.getClass()\" because \"receiver\" is null";
            return Err(Fault::null_pointer(message.to_owned()));
        }
        Ok(())
    }

    /// `object[index]`
    pub(crate) fn get_index(
        &mut self,
        object: Value,
        index: Value,
    ) -> rustgroovy_runtime::Result<Value> {
        if self.own_class(object).is_some() || self.java_class(object).is_some() {
            return self.invoke(object, "getAt", &[index]);
        }
        get_at(self, object, index)
    }

    /// `object[index] = value`
    pub(crate) fn put_index(
        &mut self,
        object: Value,
        index: Value,
        value: Value,
    ) -> rustgroovy_runtime::Result<()> {
        if self.own_class(object).is_some() || self.java_class(object).is_some() {
            return self.invoke(object, "putAt", &[index, value]).map(drop);
        }
        put_at(self, object, index, value)
    }

    /// Creates a closure that shares the variables around it.
    #[inline(never)]
    pub(crate) fn closure(&mut self, index: usize) -> Value {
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

    #[inline(never)]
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
fn null_unboxed(class: Class, source: Option<&str>) -> Box<Fault> {
    let Some(source) = source else {
        return Fault::unsupported("null as the value of this expression");
    };
    let boxed = class.boxed().name();
    let method = format!("{boxed}.{}Value()", class.name());
    Fault::null_pointer(format!(
        "Cannot invoke \"{method}\" because {source} is null"
    ))
}
