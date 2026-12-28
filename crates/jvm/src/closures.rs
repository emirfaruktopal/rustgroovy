//! Closures that Java code calls.

use std::collections::HashMap;
use std::io::{self, Write};

use rustgroovy_runtime::{Class, Fault, Handle, Heap, Result, Value, identity};

use crate::{Changes, Jvm, State, invalid, put_int};

/// How deep closures and Java code can call each other.
const MAX_DEPTH: usize = 500;

/// What Java code does after a request.
#[derive(Debug)]
pub enum Reply {
    /// It returned this.
    Value(Value),
    /// It waits for the result of a closure.
    Called(Callback),
}

/// A call of a closure.
#[derive(Debug)]
pub struct Callback {
    /// The closure, or the object that was made from it.
    pub closure: Value,
    /// The method that Java code called.
    pub name: String,
    pub args: Vec<Value>,
    /// What Java needs as the result.
    pub returns: Returned,
}

/// What a closure must return to Java.
#[derive(Debug, Clone, Copy)]
pub enum Returned {
    Void,
    /// Its result as it is.
    Any,
    /// Its result, converted to this class.
    Converted(Class),
}

/// Why there is no reply.
pub(crate) enum Refused {
    /// Java code threw this.
    Thrown(Value),
    /// The exception of a closure with this number comes back.
    Own(i32),
    /// What this cannot do.
    Unsupported(String),
}

/// The closures that the JVM has objects for, by their numbers.
#[derive(Debug, Default)]
pub(crate) struct Closures {
    values: HashMap<i32, Value>,
    numbers: HashMap<Handle, i32>,
    next: i32,
}

impl Closures {
    pub(crate) fn values(&self) -> impl Iterator<Item = Value> {
        self.values.values().copied()
    }

    pub(crate) fn get(&self, number: i32) -> Option<Value> {
        self.values.get(&number).copied()
    }

    fn number(&mut self, handle: Handle) -> i32 {
        *self.numbers.entry(handle).or_insert_with(|| {
            self.next += 1;
            self.values.insert(self.next, Value::Object(handle));
            self.next
        })
    }

    pub(crate) fn remove(&mut self, number: i32) {
        if let Some(Value::Object(handle)) = self.values.remove(&number) {
            self.numbers.remove(&handle);
        }
    }
}

impl Jvm {
    pub(crate) fn put_closure(
        &self,
        state: &mut State,
        out: &mut Vec<u8>,
        heap: &Heap,
        value: Value,
    ) -> Result<()> {
        let Value::Object(handle) = value else {
            unreachable!("closures are objects");
        };
        // Without an interface it is a closure, as whose class the JVM cannot see it.
        let interface = match value.as_proxy(heap) {
            Some((class, _)) => self.number(state, class)?,
            None => -1,
        };
        out.push(b'p');
        put_int(out, state.closures.number(handle));
        put_int(out, interface);
        let closure = value.as_proxy(heap).map_or(value, |(_, closure)| closure);
        put_int(out, identity(closure));
        Ok(())
    }

    /// Returns the result of a closure to the Java code that called it, or what
    /// it threw.
    pub fn answer(
        &self,
        heap: &mut Heap,
        result: std::result::Result<Value, (Value, Box<Fault>)>,
        out: &mut dyn Write,
    ) -> Result<Reply> {
        let mut state = self.state.borrow_mut();
        let state = &mut *state;
        state.depth -= 1;
        let mut changes = Changes::default();
        let request = match result {
            Ok(value) => self.answer_request(state, heap, &mut changes, b'V', value),
            Err((value, fault)) => {
                if self.is_known_there(state, value.class(heap)) {
                    match self.answer_request(state, heap, &mut changes, b'X', value) {
                        // For example because its cause cannot be passed.
                        Err(_) => {
                            Self::forget(state, &changes);
                            changes = Changes::default();
                            self.own_request(state, heap, &mut changes, value, fault)
                        }
                        request => request,
                    }
                } else {
                    self.own_request(state, heap, &mut changes, value, fault)
                }
            }
        };
        let request = match request {
            Ok(request) => request,
            Err(fault) => {
                Self::forget(state, &changes);
                return Err(fault);
            }
        };
        let mut message = self.changes_message(state, heap, changes)?;
        message.extend(request);
        state.exchange(heap, &message, out)
    }

    fn is_known_there(&self, state: &mut State, class: Option<Class>) -> bool {
        class.is_some_and(|class| class.index().is_none() && self.number(state, class).is_ok())
    }

    fn answer_request(
        &self,
        state: &mut State,
        heap: &Heap,
        changes: &mut Changes,
        kind: u8,
        value: Value,
    ) -> Result<Vec<u8>> {
        let mut request = vec![kind];
        self.put_value(state, heap, &mut request, changes, value)?;
        self.put_unsent(state, heap, changes)?;
        Ok(request)
    }

    /// Throws an exception of the closest class that Java has. It has to come
    /// back, because Java code cannot see what it really is.
    fn own_request(
        &self,
        state: &mut State,
        heap: &Heap,
        changes: &mut Changes,
        value: Value,
        fault: Box<Fault>,
    ) -> Result<Vec<u8>> {
        let mut class = value.class(heap);
        while !self.is_known_there(state, class) {
            class = class.and_then(Class::superclass);
            if class.is_none() {
                return Err(fault);
            }
        }
        let class = self.number(state, class.unwrap_or(Class::Object))?;
        let mut request = vec![b'Y'];
        put_int(&mut request, state.next_fault);
        put_int(&mut request, class);
        state.faults.insert(state.next_fault, fault);
        state.next_fault += 1;
        self.put_unsent(state, heap, changes)?;
        Ok(request)
    }
}

impl State {
    /// Lets Java code run until it returns or calls a closure.
    pub(crate) fn exchange(
        &mut self,
        heap: &mut Heap,
        request: &[u8],
        out: &mut dyn Write,
    ) -> Result<Reply> {
        let reply = self.reply(heap, request, out);
        match self.checked(reply)? {
            Ok(Reply::Called(_)) if self.depth == MAX_DEPTH => Err(Fault::unsupported(format!(
                "closures and Java code that call each other more than {MAX_DEPTH} times"
            ))),
            Ok(reply) => {
                self.depth += usize::from(matches!(reply, Reply::Called(_)));
                Ok(reply)
            }
            Err(Refused::Thrown(value)) => Err(Box::new(Fault::Thrown(value, None))),
            Err(Refused::Own(number)) => {
                let fault = self.faults.remove(&number);
                Err(fault.expect("each exception comes back once"))
            }
            Err(Refused::Unsupported(message)) => Err(Fault::unsupported(message)),
        }
    }

    fn reply(
        &mut self,
        heap: &mut Heap,
        request: &[u8],
        out: &mut dyn Write,
    ) -> io::Result<std::result::Result<Reply, Refused>> {
        let kind = match self.running()?.request(request, out)? {
            Ok(kind) => kind,
            Err(message) => return Ok(Err(Refused::Unsupported(message))),
        };
        let reply = match kind {
            b'V' => match self.running()?.byte()? {
                0 => Ok(Reply::Value(self.value(heap)?)),
                1 => Err(Refused::Thrown(self.value(heap)?)),
                _ => Err(Refused::Own(self.running()?.int()?)),
            },
            b'B' => {
                let process = self.running()?;
                let number = process.int()?;
                let name = process.text()?.to_output();
                let returns = match process.int()? {
                    -2 => Returned::Void,
                    -1 => Returned::Any,
                    class => Returned::Converted(self.numbered(class)?),
                };
                let mut args = Vec::new();
                for _ in 0..self.running()?.int()? {
                    args.push(self.value(heap)?);
                }
                let closure = self.closures.get(number);
                Ok(Reply::Called(Callback {
                    closure: closure.ok_or_else(|| invalid("unknown closure from Java"))?,
                    name,
                    args,
                    returns,
                }))
            }
            _ => return Err(invalid("unknown answer from Java")),
        };
        self.take_changes(heap)?;
        Ok(reply)
    }
}
