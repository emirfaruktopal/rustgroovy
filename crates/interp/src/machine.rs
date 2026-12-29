//! Runs the code of [`bytecode`](crate::bytecode).

use rustgroovy_diagnostics::Span;
use rustgroovy_runtime::{
    Class, ClosureKind, Cursor, Fault, Host, Object, RangeItems, Table, Value, cast, integer,
    is_case, is_true, long, map_put, new_range, step, to_text,
};
use rustgroovy_sema::hir::{Action, Body, Catch, Comparison, Function, Returns, Variable};

use crate::bytecode::{
    Code, Found, Member, New, Op, Property, Register, Site, compile, takes_registers,
};
use crate::exec::is_unsupported;
use crate::{FRAME, Interpreter, Result, at, default_value};

/// Where to go on after a call.
struct Caller<'a> {
    code: &'a Code<'a>,
    pc: usize,
    base: usize,
    /// What the method that was called returns, and the register for it.
    returns: Returns,
    dst: Register,
    scope: Scope,
}

/// Whose code runs: the closure, `this` and the class.
pub(crate) type Scope = (Value, Value, Option<usize>);

/// Where to go on after a fault, and what was running there.
struct Handler<'a> {
    code: &'a Code<'a>,
    to: usize,
    base: usize,
    scope: Scope,
    callers: usize,
    items: usize,
    faults: usize,
    records: usize,
}

/// The items that a `for` loop goes through.
enum Items {
    Value(Cursor),
    Range(RangeItems),
}

/// What is going on in code and the methods that it called.
#[derive(Default)]
struct Run<'a> {
    callers: Vec<Caller<'a>>,
    handlers: Vec<Handler<'a>>,
    items: Vec<Items>,
}

impl<'a> Interpreter<'a> {
    pub(crate) fn code_of(&self, body: &'a Body) -> Result<&'a Code<'a>> {
        let compile = || compile(self.program, &self.state.constants, body);
        let code = self.codes[body.number].get_or_init(compile).as_ref();
        code.ok_or_else(|| Fault::unsupported("code with this many variables"))
    }

    /// Runs bytecode whose registers are on top of the stack. Returns its value
    /// and the place where that was computed, or `None` without `return`.
    pub(crate) fn run_code(&mut self, code: &'a Code<'a>) -> Result<Option<(Value, Span)>> {
        let kept = self.kept.len();
        let before = (self.faults.len(), self.records.len());
        let mut run = Run::default();
        let (mut code, mut pc) = (code, 0);
        loop {
            match self.execute(&mut run, code, pc, kept) {
                Ok(value) => return Ok(value),
                Err(fault) => (code, pc) = self.handle(fault, &mut run, before)?,
            }
            self.kept.truncate(kept);
        }
    }

    /// Makes a fault pending in the code that handles it, and returns where that
    /// starts. `before` is how many faults were pending and how many values were
    /// recorded before the run.
    #[cold]
    fn handle(
        &mut self,
        fault: Box<Fault>,
        run: &mut Run<'a>,
        before: (usize, usize),
    ) -> Result<(&'a Code<'a>, usize)> {
        let handler = if is_unsupported(&fault) {
            None
        } else {
            run.handlers.pop()
        };
        let Some(handler) = handler else {
            self.frames -= run.callers.len();
            self.faults.truncate(before.0);
            self.records.truncate(before.1);
            return Err(fault);
        };
        self.frames -= run.callers.len() - handler.callers;
        run.callers.truncate(handler.callers);
        run.items.truncate(handler.items);
        self.faults.truncate(handler.faults);
        self.records.truncate(handler.records);
        self.faults.push(Some(fault));
        self.base = handler.base;
        self.set_scope(handler.scope);
        let registers = self.base + handler.code.registers;
        self.stack.resize(registers, Value::Null);
        Ok((handler.code, handler.to))
    }

    #[inline(never)]
    fn execute(
        &mut self,
        run: &mut Run<'a>,
        mut code: &'a Code<'a>,
        mut pc: usize,
        kept: usize,
    ) -> Result<Option<(Value, Span)>> {
        // Found out at the first call, as most code makes none.
        let mut max_frames = 0;
        let mut base = self.base;

        macro_rules! register {
            ($register:expr) => {
                self.stack[base + usize::from($register)]
            };
        }
        macro_rules! check {
            ($result:expr) => {
                $result.map_err(at(code.spans[pc - 1]))?
            };
        }
        // The stack may be longer than the registers after a call.
        macro_rules! reserve {
            () => {
                if self.stack.len() < base + code.registers {
                    self.stack.resize(base + code.registers, Value::Null);
                }
            };
        }
        // Forgets what the library left.
        macro_rules! clean {
            () => {
                self.stack.truncate(base + code.registers);
                self.kept.truncate(kept);
            };
        }
        // Whole numbers are written as such: a value that was put together
        // elsewhere is slow to read right after it was written.
        macro_rules! operate {
            ($op:expr, $left:expr, $right:expr, [$($dst:expr),+], |$value:ident| $else:expr) => {
                match ($left, $right) {
                    (Value::Integer(x), Value::Integer(y)) if let Some(n) = integer($op, x, y) => {
                        $(register!($dst) = Value::Integer(n);)+
                    }
                    (Value::Long(x), Value::Integer(y))
                        if let Some(n) = long($op, x, y.into()) =>
                    {
                        $(register!($dst) = Value::Long(n);)+
                    }
                    (Value::Long(x), Value::Long(y)) if let Some(n) = long($op, x, y) => {
                        $(register!($dst) = Value::Long(n);)+
                    }
                    (left, right) => {
                        let $value = check!(self.operate($op, left, right));
                        $else;
                    }
                }
            };
        }
        macro_rules! leave {
            ($value:expr) => {{
                let value = $value;
                let Some(caller) = run.callers.pop() else {
                    return Ok(value);
                };
                self.frames -= 1;
                let value = self.returned(caller.returns, value)?;
                (code, pc, base) = (caller.code, caller.pc, caller.base);
                self.base = base;
                self.set_scope(caller.scope);
                reserve!();
                register!(caller.dst) = value;
            }};
        }

        // Goes on in the code of a method or closure, whose registers start at
        // `$base` with this many values that are already there.
        macro_rules! enter {
            ($function:expr, $callee:expr, $scope:expr, $dst:expr, $base:expr, $given:expr) => {{
                let function: &'a Function = $function;
                if self.frames >= max_frames {
                    max_frames = self.max_frames();
                    if self.frames >= max_frames {
                        check!(Err(Fault::bare("java.lang.StackOverflowError")));
                    }
                }
                self.frames += 1;
                run.callers.push(Caller {
                    code,
                    pc,
                    base,
                    returns: function.returns,
                    dst: $dst,
                    scope: self.scope(),
                });
                self.set_scope($scope);
                (code, pc, base) = ($callee, 0, $base);
                self.base = base;
                reserve!();
                self.stack[base + $given..base + function.body.slots].fill(Value::Null);
                self.safepoint();
                continue;
            }};
        }

        loop {
            let op = code.ops[pc];
            pc += 1;
            match op {
                Op::Load { dst, value } => register!(dst) = code.values[value as usize],
                Op::Move { dst, src } => register!(dst) = register!(src),
                Op::Operate {
                    op,
                    dst,
                    left,
                    right,
                } => {
                    let (left, right) = (register!(left), register!(right));
                    operate!(op, left, right, [dst], |value| register!(dst) = value);
                }
                Op::OperateInteger {
                    op,
                    dst,
                    left,
                    right,
                } => {
                    let (left, right) = (register!(left), Value::Integer(right));
                    operate!(op, left, right, [dst], |value| register!(dst) = value);
                }
                Op::Compare {
                    op,
                    primitive,
                    dst,
                    left,
                    right,
                } => {
                    let (left, right) = (register!(left), register!(right));
                    let span = code.spans[pc - 1];
                    register!(dst) = self.compare(op, left, right, primitive, span)?;
                }
                Op::JumpCompare {
                    op,
                    primitive,
                    when,
                    left,
                    right,
                    to,
                } => {
                    let (left, right) = (register!(left), register!(right));
                    let holds = match compare_integers(op, left, right) {
                        Some(holds) => holds,
                        None => {
                            let span = code.spans[pc - 1];
                            let result = self.compare(op, left, right, primitive, span)?;
                            result == Value::Boolean(true)
                        }
                    };
                    if holds == when {
                        pc = to as usize;
                    }
                }
                Op::JumpCompareInteger {
                    op,
                    primitive,
                    when,
                    left,
                    right,
                    to,
                } => {
                    let (left, right) = (register!(left), Value::Integer(right));
                    let holds = match compare_integers(op, left, right) {
                        Some(holds) => holds,
                        None => {
                            let span = code.spans[pc - 1];
                            let result = self.compare(op, left, right, primitive, span)?;
                            result == Value::Boolean(true)
                        }
                    };
                    if holds == when {
                        pc = to as usize;
                    }
                }
                Op::JumpIf { when, src, to } => {
                    let holds = match register!(src) {
                        Value::Boolean(value) => value,
                        value => check!(is_true(self, value)),
                    };
                    if holds == when {
                        pc = to as usize;
                    }
                }
                Op::Jump { to } => pc = to as usize,
                Op::Not { dst, src } => {
                    let value = register!(src);
                    let holds = check!(is_true(self, value));
                    register!(dst) = Value::Boolean(!holds);
                }
                Op::Store { slot, src, class } => {
                    let value = register!(src);
                    let class = code.classes[class as usize];
                    register!(slot) = check!(self.converted(value, class));
                }
                Op::Update {
                    op,
                    dst,
                    slot,
                    right,
                    class,
                } => {
                    let (old, right) = (register!(slot), register!(right));
                    // The variable accepts the class that it had before.
                    operate!(op, old, right, [slot, dst], |value| {
                        register!(dst) = value;
                        let class = code.classes[class as usize];
                        register!(slot) = check!(self.converted(value, class));
                    });
                }
                Op::Step {
                    increment,
                    prefix,
                    dst,
                    slot,
                    class,
                } => {
                    let old = register!(slot);
                    if let Value::Integer(n) = old {
                        let new = n.wrapping_add(if increment { 1 } else { -1 });
                        register!(slot) = Value::Integer(new);
                        register!(dst) = Value::Integer(if prefix { new } else { n });
                        continue;
                    }
                    let new = check!(step(self, old, increment));
                    register!(dst) = new;
                    let class = code.classes[class as usize];
                    register!(slot) = check!(self.converted(new, class));
                    if !prefix {
                        register!(dst) = old;
                    }
                }
                Op::Read { dst, variable } => {
                    let value = check!(self.read(code.variables[variable as usize]));
                    register!(dst) = value;
                }
                Op::Write { src, variable } => {
                    let value = register!(src);
                    check!(self.write(code.variables[variable as usize], value));
                }
                Op::Round => {
                    clean!();
                    self.safepoint();
                }
                Op::Call { site, dst, start } => {
                    let site = &code.sites[site as usize];
                    let from = base + usize::from(start);
                    let is_method = self.closure == Value::Null && self.class.is_some();
                    if is_method {
                        let this = self.this;
                        if let Some((function, callee)) = self.method_at(site, this, from) {
                            let scope = (Value::Null, this, function.class);
                            enter!(function, callee, scope, dst, from, site.args);
                        }
                    } else if let Some(function) = site.direct
                        && (self.categories.is_empty() || !self.is_in_category(site.name))
                        && (self.closure == Value::Null || self.has_plain_scope(self.closure))
                        && self.all_fit(function, from)
                        && let Ok(callee) = self.code_of(&function.body)
                    {
                        let scope = (Value::Null, Value::Script, None);
                        enter!(function, callee, scope, dst, from, site.args);
                    }
                    let top = self.stack.len();
                    self.stack.extend_from_within(from..from + site.args);
                    let result = self.with_casts(&site.casts, top, |this| {
                        if is_method
                            && !site.casts.is_empty()
                            && let Some(class) = this.static_only(site.name)
                        {
                            return this.call_value(class, site.name, top);
                        }
                        this.call_name(site.name, site.functions, top)
                    });
                    let value = check!(result);
                    clean!();
                    register!(dst) = value;
                }
                Op::CallMethod { site, dst, start } => {
                    let site = &code.sites[site as usize];
                    let receiver = register!(start);
                    let from = base + usize::from(start) + 1;
                    let count = site.args;
                    if let Some((function, callee)) = self.method_at(site, receiver, from) {
                        let scope = (Value::Null, receiver, function.class);
                        enter!(function, callee, scope, dst, from, count);
                    }
                    if site.name == "call"
                        && site.casts.is_empty()
                        && let Some((function, shared)) = self.closure_at(receiver, from, count)
                        && let Ok(callee) = self.code_of(&function.body)
                    {
                        // After the registers of this code, because the shared
                        // variables come before the arguments.
                        let new = base + code.registers;
                        if self.stack.len() < new + callee.registers {
                            self.stack.resize(new + callee.registers, Value::Null);
                        }
                        self.stack.copy_within(from..from + count, new + shared);
                        let this = self.share(receiver, new);
                        let scope = (receiver, this, function.class);
                        enter!(function, callee, scope, dst, new, shared + count);
                    }
                    let top = self.stack.len();
                    self.stack.extend_from_within(from..from + count);
                    let result = self.with_casts(&site.casts, top, |this| {
                        this.call_direct(receiver, site.name, top)
                    });
                    let value = check!(result);
                    clean!();
                    register!(dst) = value;
                }
                Op::CallEach { site, dst, start } => {
                    let site = &code.sites[site as usize];
                    let from = base + usize::from(start) + 1;
                    let args = self.stack[from..from + site.args].to_vec();
                    let result = self.spread(register!(start), |this, item| {
                        this.invoke(item, site.name, &args)
                    });
                    let value = check!(result);
                    clean!();
                    register!(dst) = value;
                }
                Op::CallSuper { site, dst, start } => {
                    let site = &code.sites[site as usize];
                    let from = base + usize::from(start);
                    let top = self.stack.len();
                    self.stack.extend_from_within(from..from + site.args);
                    let value = check!(self.call_super(site.name, top));
                    clean!();
                    register!(dst) = value;
                }
                Op::New { new, dst, start } => {
                    let from = base + usize::from(start);
                    let value = check!(self.create(&code.news[new as usize], from));
                    clean!();
                    register!(dst) = value;
                }
                Op::Construct {
                    is_super,
                    args,
                    start,
                } => {
                    let from = base + usize::from(start);
                    let top = self.stack.len();
                    self.stack
                        .extend_from_within(from..from + usize::from(args));
                    check!(self.call_constructor(is_super, top));
                    clean!();
                }
                Op::ReadShared { dst, slot } => {
                    let Some(Object::Variable(value)) = self.state.heap.object(register!(slot))
                    else {
                        unreachable!("shared variables are objects")
                    };
                    register!(dst) = *value;
                }
                Op::WriteShared { slot, src, class } => {
                    let class = code.classes[class as usize];
                    let value = check!(self.converted(register!(src), class));
                    let variable = self.state.heap.object_mut(register!(slot));
                    if let Some(Object::Variable(variable)) = variable {
                        *variable = value;
                    }
                }
                Op::ReadField { dst, slot } => {
                    register!(dst) = self.field(self.this, slot.into());
                }
                Op::WriteField { slot, src, class } => {
                    let class = code.classes[class as usize];
                    let value = check!(self.converted(register!(src), class));
                    self.set_field(self.this, slot.into(), value);
                }
                Op::This { dst } => register!(dst) = self.this,
                Op::Get {
                    property,
                    dst,
                    object,
                } => {
                    let property = &code.properties[property as usize];
                    let receiver = register!(object);
                    match self.member_at(property, receiver, Self::readable) {
                        Member::Field(slot, _) => {
                            register!(dst) = self.field(receiver, slot);
                            continue;
                        }
                        Member::Getter(function) => {
                            if let Ok(callee) = self.code_of(&function.body) {
                                let scope = (Value::Null, receiver, function.class);
                                enter!(function, callee, scope, dst, base + code.registers, 0);
                            }
                        }
                        Member::Other => {}
                    }
                    let value = match check!(self.read_text_category(receiver, property.name)) {
                        Some(value) => value,
                        None => check!(self.read_direct(receiver, property.name)),
                    };
                    clean!();
                    register!(dst) = value;
                }
                Op::GetEach {
                    property,
                    dst,
                    object,
                } => {
                    let name = code.properties[property as usize].name;
                    let read = |this: &mut Self, item| this.read_direct(item, name);
                    let value = check!(self.spread(register!(object), read));
                    clean!();
                    register!(dst) = value;
                }
                Op::Set {
                    property,
                    object,
                    src,
                } => {
                    let property = &code.properties[property as usize];
                    let (receiver, value) = (register!(object), register!(src));
                    if let Member::Field(slot, class) =
                        self.member_at(property, receiver, Self::writable)
                        && self.fits(value, class)
                    {
                        self.set_field(receiver, slot, value);
                        continue;
                    }
                    check!(self.write_property(receiver, property.name, value));
                    clean!();
                }
                Op::GetIndex { dst, object, index } => {
                    let (receiver, index) = (register!(object), register!(index));
                    if let Value::Integer(n @ 0..) = index
                        && let Some(Object::List(list)) = self.state.heap.object(receiver)
                    {
                        let item = list.items.get(n as usize);
                        register!(dst) = item.copied().unwrap_or(Value::Null);
                        continue;
                    }
                    let value = check!(self.get_index(receiver, index));
                    clean!();
                    register!(dst) = value;
                }
                Op::SetIndex { object, index, src } => {
                    let (receiver, value) = (register!(object), register!(src));
                    let index = register!(index);
                    if let Value::Integer(n @ 0..) = index
                        && let Some(list) = self.state.heap.list_mut(receiver)
                        && let Some(item) = list.items.get_mut(n as usize)
                    {
                        *item = value;
                        continue;
                    }
                    check!(self.put_index(receiver, index, value));
                    clean!();
                }
                Op::JumpNull { dst, src, to } => {
                    if register!(src) == Value::Null {
                        register!(dst) = Value::Null;
                        pc = to as usize;
                    }
                }
                Op::Return { src } => {
                    leave!(Some((register!(src), code.spans[pc - 1])));
                }
                Op::End => leave!(None),
                Op::Apply {
                    expr,
                    dst,
                    left,
                    right,
                } => {
                    let (left, right) = (register!(left), register!(right));
                    let expr = code.exprs[expr as usize];
                    let value = check!(self.apply(expr, left, right));
                    clean!();
                    register!(dst) = value;
                }
                Op::CallSpecial { call, dst, start } => {
                    let from = base + usize::from(start);
                    let call = &code.specials[call as usize];
                    let value = check!(self.call_special(call, from));
                    clean!();
                    register!(dst) = value;
                }
                Op::List { dst, start, count } => {
                    let from = base + usize::from(start);
                    let items = self.stack[from..from + usize::from(count)].to_vec();
                    register!(dst) = self.state.heap.list(items);
                }
                Op::Append { list, src } => {
                    let (list, value) = (register!(list), register!(src));
                    self.state.heap.push(list, value);
                }
                Op::AppendAll { list, src } => {
                    let (list, value) = (register!(list), register!(src));
                    check!(self.append_all(list, value));
                    clean!();
                }
                Op::Map { dst } => {
                    let map = Table::default();
                    register!(dst) = self.state.heap.map(Class::LinkedHashMap, map);
                }
                Op::Put { map, key, src } => {
                    let (map, key, value) = (register!(map), register!(key), register!(src));
                    check!(map_put(self, map, key, value));
                    clean!();
                }
                Op::PutAll { map, src } => {
                    let (map, other) = (register!(map), register!(src));
                    check!(self.put_all(map, other));
                    clean!();
                }
                Op::GString { text, dst, start } => {
                    let (texts, count) = code.texts[text as usize];
                    let from = base + usize::from(start);
                    let values = self.stack[from..from + count].to_vec();
                    register!(dst) = self.state.heap.gstring(texts.clone(), values);
                }
                Op::Range {
                    dst,
                    from,
                    exclude_from,
                    exclude_to,
                } => {
                    let (from, to) = (register!(from), register!(from + 1));
                    let exclude = (exclude_from, exclude_to);
                    let range = check!(new_range(self, from, to, exclude));
                    clean!();
                    register!(dst) = range;
                }
                Op::Closure { closure, dst } => {
                    register!(dst) = self.closure(closure as usize);
                }
                Op::Text { value, is_name } => {
                    let text = check!(self.text_of(register!(value), is_name));
                    clean!();
                    register!(value) = text;
                }
                Op::GetNamed {
                    dst,
                    object,
                    name,
                    each,
                } => {
                    let (object, name) = (register!(object), register!(name));
                    let value = check!(self.get_named(object, name, each));
                    clean!();
                    register!(dst) = value;
                }
                Op::SetNamed { object, name, src } => {
                    let (object, name) = (register!(object), register!(name));
                    check!(self.set_named(object, name, register!(src)));
                    clean!();
                }
                Op::Items { src } => {
                    let value = register!(src);
                    let source = check!(self.start_items(&mut run.items, value));
                    clean!();
                    register!(src + 1) = source;
                }
                Op::RangeItems {
                    from,
                    exclude_from,
                    exclude_to,
                } => {
                    let (from, to) = (register!(from), register!(from + 1));
                    let exclude = (exclude_from, exclude_to);
                    check!(self.start_range(&mut run.items, from, to, exclude));
                    clean!();
                }
                Op::Next { round, to } => {
                    let item = match run.items.last_mut().expect("a loop has items") {
                        Items::Value(cursor) => cursor.next(self),
                        Items::Range(range) => range.next(self),
                    };
                    let Some(item) = check!(item) else {
                        pc = to as usize;
                        continue;
                    };
                    let round = &code.rounds[round as usize];
                    // The next item of a range is computed from this one.
                    register!(round.item) = item;
                    let item = check!(self.converted(item, round.class));
                    self.declare(round.slot, round.shared, item);
                    clean!();
                    self.safepoint();
                }
                Op::EndItems => {
                    run.items.pop();
                }
                Op::JumpCase { value, subject, to } => {
                    let (value, subject) = (register!(value), register!(subject));
                    let matches = check!(is_case(self, value, subject));
                    clean!();
                    if matches {
                        pc = to as usize;
                    }
                }
                Op::Item { dst, src, index } => {
                    let value = register!(src);
                    let item = check!(self.item_of(value, index.into()));
                    clean!();
                    register!(dst) = item;
                }
                Op::Declare { src, variable } => {
                    let value = Some(register!(src));
                    check!(self.declare_variable(code.variables[variable as usize], value));
                }
                Op::Throw { src } => {
                    let value = register!(src);
                    if value == Value::Null {
                        let message = "Cannot throw exception because \"null\" is null";
                        check!(Err(Fault::null_pointer(message)));
                    }
                    return Err(Box::new(Fault::Thrown(value, Some(code.spans[pc - 1]))));
                }
                Op::Assert { mark } => {
                    register!(mark) = Value::Integer(self.records.len() as i32);
                }
                Op::Record { src, column } => {
                    self.records.push((column as usize, register!(src)));
                }
                Op::Fail {
                    statement,
                    mark,
                    start,
                } => {
                    let mark = register!(mark);
                    let from = base + usize::from(start);
                    check!(self.fail(code.asserts[statement as usize], mark, from));
                }
                Op::EndAssert { mark } => {
                    if let Value::Integer(mark) = register!(mark) {
                        self.records.truncate(mark as usize);
                    }
                }
                Op::Try { to } => run.handlers.push(Handler {
                    code,
                    to: to as usize,
                    base,
                    scope: self.scope(),
                    callers: run.callers.len(),
                    items: run.items.len(),
                    faults: self.faults.len(),
                    records: self.records.len(),
                }),
                Op::EndTry => {
                    run.handlers.pop();
                }
                Op::Catch { catches } => {
                    pc = self.catch(&code.catches[catches as usize])?;
                }
                Op::Finally => self.faults.push(None),
                Op::EndFinally => {
                    if let Some(fault) = self.faults.pop().flatten() {
                        return Err(fault);
                    }
                }
                Op::Forget => {
                    self.faults.pop();
                }
                Op::Close { variable } => {
                    check!(self.close(code.variables[variable as usize]));
                    clean!();
                }
            }
        }
    }

    // These are apart to keep the frame of `execute` small.

    /// Starts a `for` loop. Returns what must be kept besides the value.
    #[inline(never)]
    fn start_items(&mut self, items: &mut Vec<Items>, value: Value) -> Result<Value> {
        let cursor = if let Some(Object::GString(_)) = self.state.heap.object(value) {
            Cursor::of_text(to_text(self, value)?)
        } else {
            Cursor::new(self, value)?
        };
        // It can depend on an iterator that the value made.
        let source = cursor.source();
        items.push(Items::Value(cursor));
        Ok(source)
    }

    #[inline(never)]
    fn start_range(
        &mut self,
        items: &mut Vec<Items>,
        from: Value,
        to: Value,
        exclude: (bool, bool),
    ) -> Result<()> {
        items.push(Items::Range(RangeItems::new(self, from, to, exclude)?));
        Ok(())
    }

    /// Gives the pending fault to the first `catch` block that handles it.
    /// Returns where that starts.
    #[inline(never)]
    fn catch(&mut self, catches: &[(&Catch, usize)]) -> Result<usize> {
        let fault = self.faults.pop().flatten().expect("a fault is pending");
        let value = self.exception(&fault)?;
        let class = value.class(&self.state.heap).unwrap_or(Class::Object);
        let handles = |catch: &Catch| catch.classes.iter().any(|caught| class.extends(*caught));
        let Some((catch, to)) = catches.iter().find(|(catch, _)| handles(catch)) else {
            return Err(fault);
        };
        self.declare(catch.slot, catch.shared, value);
        Ok(*to)
    }

    /// Closes the resource of a `try`.
    #[inline(never)]
    fn close(&mut self, variable: Variable) -> Result<()> {
        let resource = self.read(variable)?;
        if resource == Value::Null {
            return Ok(());
        }
        match self.invoke(resource, "close", &[]) {
            // Java adds the exception of `close` to the other one.
            Err(fault) if !is_unsupported(&fault) && !matches!(self.faults.last(), Some(None)) => {
                Ok(())
            }
            result => result.map(drop),
        }
    }

    /// An item of the value of `(a, b) = value`.
    #[inline(never)]
    fn item_of(&mut self, value: Value, index: usize) -> Result<Value> {
        let heap = &self.state.heap;
        if value.is(heap, Class::Map) || value.is(heap, Class::Set) {
            return self.refuse("multiple assignment from this value");
        }
        match heap.object(value) {
            Some(Object::Array(array)) if index >= array.items.len() => Ok(Value::Null),
            _ => self.get_index(value, Value::Integer(index as i32)),
        }
    }

    #[inline(always)]
    pub(crate) fn scope(&self) -> Scope {
        (self.closure, self.this, self.class)
    }

    #[inline(always)]
    pub(crate) fn set_scope(&mut self, scope: Scope) {
        (self.closure, self.this, self.class) = scope;
    }

    /// Whether the arguments from `from` on need no conversion.
    #[inline(always)]
    fn all_fit(&self, function: &Function, from: usize) -> bool {
        let mut args = self.stack[from..].iter().zip(&function.params);
        args.all(|(value, param)| self.fits(*value, param.class))
    }

    /// The method that a call means, if its code can go on with the registers of
    /// the arguments.
    #[inline(always)]
    fn method_at(
        &self,
        site: &Site<'a>,
        receiver: Value,
        from: usize,
    ) -> Option<(&'a Function, &'a Code<'a>)> {
        let index = receiver.as_instance(&self.state.heap)?.class.index()?;
        if !self.categories.is_empty() || !self.state.meta.is_empty() {
            return None;
        }
        let key = (index, self.class);
        let method = match site.found.get() {
            Some(found) if found.key == key => found.method,
            _ => {
                let method = self.find_method(index, site.name, site.args);
                site.found.set(Some(Found { key, method }));
                method
            }
        };
        let function = method?;
        if !self.all_fit(function, from) {
            return None;
        }
        Some((function, self.code_of(&function.body).ok()?))
    }

    /// What a property of an object means, or `Other` if that can change.
    #[inline(always)]
    fn member_at(
        &self,
        property: &Property<'a>,
        receiver: Value,
        find: fn(&Self, usize, &str) -> Member<'a>,
    ) -> Member<'a> {
        let object = receiver.as_instance(&self.state.heap);
        let Some(index) = object.and_then(|object| object.class.index()) else {
            return Member::Other;
        };
        if !self.categories.is_empty() || !self.state.meta.is_empty() {
            return Member::Other;
        }
        let key = (index, self.class);
        if let Some((found, member)) = property.found.get()
            && found == key
        {
            return member;
        }
        let member = find(self, index, property.name);
        property.found.set(Some((key, member)));
        member
    }

    #[inline(never)]
    fn find_method(&self, index: usize, name: &str, args: usize) -> Option<&'a Function> {
        let methods = self.methods(index, name, false);
        let private = self.replaced_private(index, name);
        let own = if private.is_empty() {
            &methods.own
        } else {
            &private
        };
        let [(class, number)] = own[..] else {
            return None;
        };
        let class = self.code(class);
        let method = &class.methods[number];
        let is_simple = !methods.in_library
            && !method.is_static
            && matches!(method.action, Action::Run)
            && class.captures.is_empty();
        (is_simple && takes_registers(&method.function, args, 0)).then_some(&method.function)
    }

    /// The code of a closure and the number of variables that it shares, if it
    /// can go on with copies of these arguments.
    #[inline(always)]
    pub(crate) fn closure_at(
        &self,
        closure: Value,
        from: usize,
        count: usize,
    ) -> Option<(&'a Function, usize)> {
        let closure = closure.as_closure(&self.state.heap)?;
        let ClosureKind::Code { index, captured } = &closure.kind else {
            return None;
        };
        let function = &self.program.closures[*index].function;
        let shared = captured.len();
        (takes_registers(function, count, shared) && self.all_fit(function, from))
            .then_some((function, shared))
    }

    /// Copies the variables that a closure shares to its registers. Returns
    /// its `this`.
    #[inline(always)]
    pub(crate) fn share(&mut self, closure: Value, base: usize) -> Value {
        let closure = closure.as_closure(&self.state.heap);
        let closure = closure.expect("only closures have shared variables");
        if let ClosureKind::Code { captured, .. } = &closure.kind {
            self.stack[base..][..captured.len()].copy_from_slice(captured);
        }
        closure.this
    }

    /// `new Type(args)`, whose arguments are on the stack from `from` on.
    #[inline(never)]
    pub(crate) fn create(&mut self, new: &New, mut from: usize) -> Result<Value> {
        let outer = new.has_outer.then(|| self.stack[from]);
        from += usize::from(new.has_outer);
        let constant = new.constant.map(|(name, ordinal)| {
            let name = self.state.heap.string(name.as_str());
            self.stack.push(name);
            (name, *ordinal)
        });
        let start = self.stack.len();
        self.stack.extend_from_within(from..from + new.args);
        self.copy_casts(from, start);
        self.construct(new.class, start, outer, constant)
    }

    /// How many calls inside of bytecode fit in the stack that is left.
    fn max_frames(&self) -> usize {
        self.options.stack.saturating_sub(self.native_stack()) / FRAME
    }

    /// Whether converting a value to a class returns the value itself.
    #[inline(always)]
    fn fits(&self, value: Value, class: Class) -> bool {
        match (value, class) {
            (_, Class::Object)
            | (Value::Integer(_), Class::PrimitiveInt | Class::Integer)
            | (Value::Long(_), Class::PrimitiveLong | Class::Long)
            | (Value::Double(_), Class::PrimitiveDouble | Class::Double)
            | (Value::Boolean(_), Class::PrimitiveBoolean | Class::Boolean) => true,
            _ => {
                let from = value.class(&self.state.heap);
                from.is_some_and(|from| from.extends(class.boxed()))
            }
        }
    }

    /// Converts a value to the class of a variable.
    #[inline(always)]
    pub(crate) fn converted(&mut self, value: Value, class: Class) -> Result<Value> {
        if self.fits(value, class) {
            Ok(value)
        } else {
            cast(self, value, class)
        }
    }

    /// What a method returns for the value of its code.
    #[inline(always)]
    pub(crate) fn returned(
        &mut self,
        returns: Returns,
        value: Option<(Value, Span)>,
    ) -> Result<Value> {
        match (returns, value) {
            (Returns::Void, _) => Ok(Value::Null),
            (Returns::Value(class), Some((value, span))) => {
                self.converted(value, class).map_err(at(span))
            }
            (Returns::Value(class), None) => Ok(default_value(class)),
        }
    }
}

/// Compares two values if both are `Integer`.
#[inline(always)]
fn compare_integers(op: Comparison, left: Value, right: Value) -> Option<bool> {
    let (Value::Integer(left), Value::Integer(right)) = (left, right) else {
        return None;
    };
    Some(match op {
        Comparison::Equal => left == right,
        Comparison::NotEqual => left != right,
        Comparison::Less => left < right,
        Comparison::LessEqual => left <= right,
        Comparison::Greater => left > right,
        Comparison::GreaterEqual => left >= right,
        Comparison::Order => return None,
    })
}
