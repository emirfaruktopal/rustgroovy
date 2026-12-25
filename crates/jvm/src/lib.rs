//! Reaches Java classes through a JVM in a process of its own.
//!
//! `java/Bridge.java` is the other half. Both sides wait for each other: this
//! one sends a request to the standard input of the JVM and reads its standard
//! output until the answer arrives. What Java code prints comes in between.

mod closures;
mod shared;

use std::cell::RefCell;
use std::collections::HashMap;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::rc::Rc;
use std::sync::OnceLock;

use closures::Closures;
pub use closures::{Callback, Reply, Returned};
use num_bigint::BigInt;
use rustgroovy_runtime::{
    BigDecimal, Class, ClassKind, Definition, Fault, Heap, Object, Result, Text, Value,
    is_assignable, library_exceptions,
};
use shared::{Changes, Objects};

/// `java/Bridge.java`, compiled as `CONTRIBUTING.md` describes.
const BRIDGE: &[u8] = include_bytes!("../java/Bridge.class");

/// The JVM of a script. It starts when the first class is looked for.
#[derive(Debug)]
pub struct Jvm {
    class_path: OsString,
    state: RefCell<State>,
}

#[derive(Debug, Default)]
struct State {
    process: Option<Process>,
    /// Why there is no JVM anymore.
    failure: Option<String>,
    /// What names stand for, also those without a class.
    named: HashMap<String, Option<Class>>,
    /// The classes by their number in the JVM.
    classes: HashMap<i32, Class>,
    numbers: HashMap<Class, i32>,
    methods: HashMap<(Class, String), Rc<[Method]>>,
    properties: HashMap<(Class, String, bool), Rc<Property>>,
    /// Whether a class in the JVM is above another one.
    above: HashMap<(Class, Class), bool>,
    objects: Objects,
    closures: Closures,
    /// Exceptions of closures that only pass through Java code, by the numbers
    /// that it knows.
    faults: HashMap<i32, Box<Fault>>,
    next_fault: i32,
    /// How many closures Java code is calling.
    depth: usize,
}

#[derive(Debug)]
struct Process {
    child: Child,
    /// `None` once there are no more requests.
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    /// The rest of the last answer.
    answer: io::Cursor<Vec<u8>>,
}

/// A method or constructor of a Java class.
#[derive(Debug)]
pub struct Method {
    number: i32,
    /// Whether it needs no object.
    pub is_static: bool,
    /// Whether it cannot be called from here because it is not public.
    pub is_hidden: bool,
    /// The types of its parameters.
    pub params: Vec<Class>,
}

/// How to read and write a property of a Java class.
#[derive(Debug)]
pub struct Property {
    /// Its getter.
    pub getter: Option<Method>,
    /// Reads its field, which also exists if there is a getter.
    pub reader: Option<Method>,
    /// Writes its field.
    pub writer: Option<Method>,
    /// Whether the field is final.
    pub is_final: bool,
    /// The name of its setters.
    pub setter: Option<String>,
}

impl Jvm {
    /// Prepares a JVM that finds classes in `class_path`.
    pub fn new(class_path: impl Into<OsString>) -> Self {
        Self {
            class_path: class_path.into(),
            state: RefCell::default(),
        }
    }

    /// Finds a class by its full name.
    pub fn class(&self, name: &str) -> Option<Class> {
        let mut state = self.state.borrow_mut();
        if let Some(known) = state.named.get(name) {
            return *known;
        }
        let found = self.find(&mut state, name);
        let found = state.checked(found).ok()?;
        state.named.insert(name.to_owned(), found);
        found
    }

    /// Why there is no JVM anymore, if it did not start or ended.
    pub fn failure(&self) -> Option<String> {
        self.state.borrow().failure.clone()
    }

    fn find(&self, state: &mut State, name: &str) -> io::Result<Option<Class>> {
        if state.process.is_none() && state.failure.is_none() {
            state.process = Some(Process::start(&self.class_path)?);
        }
        let mut request = vec![b'C'];
        put_text(&mut request, name.encode_utf16());
        let process = state.running()?;
        process.ask(&request, b'C', &mut io::stdout())?;
        match process.int()? {
            -1 => Ok(None),
            number => state.numbered(number).map(Some),
        }
    }

    /// The methods of a class with this name, or its constructors if that is
    /// empty.
    pub fn methods(&self, class: Class, name: &str) -> Result<Rc<[Method]>> {
        let mut state = self.state.borrow_mut();
        let key = (class, name.to_owned());
        if let Some(known) = state.methods.get(&key) {
            return Ok(Rc::clone(known));
        }
        self.number(&mut state, class)?;
        let found = state.list(class, name);
        let found = state.checked(found)?.map_err(Fault::unsupported)?;
        state.methods.insert(key, Rc::clone(&found));
        Ok(found)
    }

    /// Finds a property of a class, only a static one if `is_static`.
    pub fn property(&self, class: Class, name: &str, is_static: bool) -> Result<Rc<Property>> {
        let mut state = self.state.borrow_mut();
        let key = (class, name.to_owned(), is_static);
        if let Some(known) = state.properties.get(&key) {
            return Ok(Rc::clone(known));
        }
        let found = state.find_property(class, name, is_static);
        let found = Rc::new(state.checked(found)?.map_err(Fault::unsupported)?);
        state.properties.insert(key, Rc::clone(&found));
        Ok(found)
    }

    /// Whether a value of a class that exists here as well has a type in Java
    /// that is not known here, so that the choice of a method could be wrong.
    pub fn is_only_there(&self, param: Class, arg: Class) -> Result<bool> {
        if param.is_primitive() || arg.is_java() || is_assignable(param, Some(arg)) {
            return Ok(false);
        }
        let mut state = self.state.borrow_mut();
        if let Some(known) = state.above.get(&(param, arg)) {
            return Ok(*known);
        }
        let numbers = [self.number(&mut state, param), self.number(&mut state, arg)];
        let is_above = match numbers {
            [Ok(param), Ok(arg)] => {
                let found = state.is_above(param, arg);
                state.checked(found)?
            }
            // The JVM does not have the classes of the script and of Groovy, but
            // maybe those above them.
            [Ok(_), Err(_)] if state.failure.is_none() => {
                drop(state);
                let is_above = self.is_above_parents(param, arg)?;
                state = self.state.borrow_mut();
                is_above
            }
            _ if state.failure.is_none() => false,
            [Err(fault), _] | [_, Err(fault)] => return Err(fault),
        };
        state.above.insert((param, arg), is_above);
        Ok(is_above)
    }

    fn is_above_parents(&self, param: Class, arg: Class) -> Result<bool> {
        let hidden = match arg {
            Class::IntRange
            | Class::NumberRange
            | Class::ObjectRange
            | Class::EmptyRange
            | Class::Tuple2 => self.class("java.util.AbstractList"),
            Class::LazyMap => self.class("java.util.AbstractMap"),
            Class::GroupList => Some(Class::ArrayList),
            _ => None,
        };
        let parents = hidden.into_iter().chain(arg.superclass());
        for parent in parents.chain(arg.interfaces().iter().copied()) {
            if parent.extends(param) || self.is_only_there(param, parent)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether it is worth looking for objects that are not used anymore.
    pub fn should_collect(&self) -> bool {
        self.state.borrow().objects.should_collect()
    }

    /// What must stay because the JVM uses it, or does not know yet how the script
    /// changed it.
    pub fn roots(&self, heap: &Heap) -> Vec<Value> {
        let state = self.state.borrow();
        let mut roots = state.objects.unsent(heap);
        roots.extend(state.closures.values());
        roots.extend(state.faults.values().filter_map(|fault| match **fault {
            Fault::Thrown(value, _) => Some(value),
            _ => None,
        }));
        roots
    }

    /// Lets the JVM forget the objects that were collected.
    pub fn release(&self, heap: &Heap) {
        self.state.borrow_mut().objects.release(heap);
    }

    /// Calls a method. The arguments must fit its parameters. If `rest` is
    /// given, those from there on go into an array for the last parameter.
    /// `out` receives what the method prints. It can call a closure first, whose
    /// result [`answer`](Self::answer) takes.
    pub fn call(
        &self,
        heap: &mut Heap,
        method: &Method,
        receiver: Value,
        args: &[Value],
        rest: Option<usize>,
        out: &mut dyn Write,
    ) -> Result<Reply> {
        let mut state = self.state.borrow_mut();
        let mut changes = Changes::default();
        let request =
            self.call_request(&mut state, heap, &mut changes, method, receiver, args, rest);
        let request = match request {
            Ok(request) => request,
            Err(fault) => {
                Self::forget(&mut state, &changes);
                return Err(fault);
            }
        };
        let mut message = self.changes_message(&mut state, heap, changes)?;
        message.extend(request);
        state.exchange(heap, &message, out)
    }

    #[allow(clippy::too_many_arguments, reason = "the first three are the state")]
    fn call_request(
        &self,
        state: &mut State,
        heap: &Heap,
        changes: &mut Changes,
        method: &Method,
        receiver: Value,
        args: &[Value],
        rest: Option<usize>,
    ) -> Result<Vec<u8>> {
        let mut request = vec![b'I'];
        put_int(&mut request, method.number);
        self.put_value(state, heap, &mut request, changes, receiver)?;
        put_int(&mut request, method.params.len() as i32);
        let (fixed, rest) = args.split_at(rest.unwrap_or(args.len()));
        for arg in fixed {
            self.put_value(state, heap, &mut request, changes, *arg)?;
        }
        if fixed.len() < method.params.len() {
            let element = method.params[fixed.len()].element();
            let number = element.map(|class| self.number(state, class));
            let number = number.transpose()?.expect("the last parameter is an array");
            request.push(b'a');
            put_int(&mut request, number);
            put_int(&mut request, rest.len() as i32);
            for arg in rest {
                self.put_value(state, heap, &mut request, changes, *arg)?;
            }
        }
        self.put_unsent(state, heap, changes)?;
        Ok(request)
    }

    /// Waits until the threads of the Java code end, and passes on what they
    /// print. Returns what they did that is unsupported.
    pub fn finish(&self, out: &mut dyn Write) -> Option<String> {
        let mut process = self.state.borrow_mut().process.take()?;
        // This ends the main thread of the JVM.
        process.input = None;
        loop {
            match process.pass_on(out) {
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::Unsupported => {
                    return Some(error.to_string());
                }
                Err(_) => break,
            }
        }
        let _ = process.child.wait();
        None
    }

    /// The number of a class in the JVM.
    fn number(&self, state: &mut State, class: Class) -> Result<i32> {
        if let Some(number) = state.numbers.get(&class) {
            return Ok(*number);
        }
        let found = self.find(state, class.name());
        let found = state.checked(found)?;
        // Some classes here do not go by their name, such as the one of a key set.
        // A class of the script only shares its name with the one in the JVM.
        let class = match class.index() {
            None => found.unwrap_or(class),
            Some(_) => class,
        };
        let number = state.numbers.get(&class);
        number.copied().ok_or_else(|| {
            Fault::unsupported(format!("passing the class {} to Java", class.name()))
        })
    }

    fn put_value(
        &self,
        state: &mut State,
        heap: &Heap,
        out: &mut Vec<u8>,
        changes: &mut Changes,
        value: Value,
    ) -> Result<()> {
        if self.put_shared(state, heap, out, changes, value)? {
            return Ok(());
        }
        match value {
            Value::Null => out.push(b'n'),
            Value::Boolean(flag) => out.extend([b'Z', flag.into()]),
            Value::Character(unit) => put(out, b'C', &unit.to_be_bytes()),
            Value::Byte(n) => put(out, b'B', &n.to_be_bytes()),
            Value::Short(n) => put(out, b'S', &n.to_be_bytes()),
            Value::Integer(n) => put(out, b'I', &n.to_be_bytes()),
            Value::Long(n) => put(out, b'J', &n.to_be_bytes()),
            Value::Float(n) => put(out, b'F', &n.to_be_bytes()),
            Value::Double(n) => put(out, b'D', &n.to_be_bytes()),
            Value::Class(class) => {
                let number = self.number(state, class)?;
                put(out, b'c', &number.to_be_bytes());
            }
            Value::Script => return Err(cannot_pass("the script")),
            Value::Object(handle) => match heap.get(handle) {
                Object::String(text) => {
                    out.push(b's');
                    put_text(out, text.units());
                }
                Object::BigInteger(n) => {
                    out.push(b'i');
                    put_text(out, n.to_string().encode_utf16());
                }
                Object::BigDecimal(n) => {
                    put(out, b'd', &n.scale().to_be_bytes());
                    put_text(out, n.unscaled().to_string().encode_utf16());
                }
                Object::Instance(object) if object.class.is_java() => {
                    let [Value::Integer(number)] = object.fields[..] else {
                        unreachable!("Java objects have their number as the only field");
                    };
                    put(out, b'o', &number.to_be_bytes());
                }
                Object::Closure(_) => self.put_closure(state, out, heap, value)?,
                _ => {
                    let class = value.class(heap).map_or("null", Class::name);
                    return Err(cannot_pass(&format!("objects of {class}")));
                }
            },
        }
        Ok(())
    }
}

fn cannot_pass(what: &str) -> Box<Fault> {
    Fault::unsupported(format!("passing {what} to Java"))
}

fn put(out: &mut Vec<u8>, kind: u8, bytes: &[u8]) {
    out.push(kind);
    out.extend(bytes);
}

fn put_int(out: &mut Vec<u8>, n: i32) {
    out.extend(n.to_be_bytes());
}

fn put_text(out: &mut Vec<u8>, units: impl Iterator<Item = u16>) {
    let start = out.len();
    put_int(out, 0);
    let mut len = 0_i32;
    for unit in units {
        out.extend(unit.to_be_bytes());
        len += 1;
    }
    out[start..start + 4].copy_from_slice(&len.to_be_bytes());
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

impl State {
    fn running(&mut self) -> io::Result<&mut Process> {
        self.process.as_mut().ok_or_else(|| invalid("no JVM"))
    }

    /// Gives up the JVM after an error, since the next answer could belong to
    /// an earlier request.
    fn checked<T>(&mut self, result: io::Result<T>) -> Result<T> {
        result.map_err(|error| {
            if error.kind() == io::ErrorKind::Unsupported {
                self.process = None;
                self.failure = Some(error.to_string());
                return Fault::unsupported(error.to_string());
            }
            if self.failure.is_none() {
                self.failure = Some(match self.process.take() {
                    Some(mut process) => process.explain(&error),
                    None => error.to_string(),
                });
            }
            let failure = self.failure.as_deref().unwrap_or_default();
            Fault::unsupported(format!("going on without Java ({failure})"))
        })
    }

    /// The class with this number in the JVM. One that also exists here is that.
    fn numbered(&mut self, number: i32) -> io::Result<Class> {
        if let Some(class) = self.classes.get(&number) {
            return Ok(*class);
        }
        let process = self.running()?;
        // This can happen while another answer is read.
        let outer = std::mem::take(&mut process.answer);
        let class = self.describe(number)?;
        self.running()?.answer = outer;
        self.classes.insert(number, class);
        self.numbers.insert(class, number);
        Ok(class)
    }

    fn describe(&mut self, number: i32) -> io::Result<Class> {
        let process = self.running()?;
        let mut request = vec![b'D'];
        put_int(&mut request, number);
        process.ask(&request, b'D', &mut io::stdout())?;
        let name = process.text()?.to_output();
        let simple_name = process.text()?.to_output();
        let kind = match process.byte()? {
            0 => ClassKind::Class,
            1 => ClassKind::Abstract,
            _ => ClassKind::Interface,
        };
        let (above, element) = (process.int()?, process.int()?);
        let functional = usize::try_from(process.int()?).ok();
        let interfaces = process.ints()?;
        let class = if element >= 0 {
            let element = self.numbered(element)?;
            element.array_of().expect("there are no arrays of `void`")
        } else if let Some(known) = Class::named(&name).or_else(|| shared::class(&name)) {
            known
        } else {
            let superclass = match above {
                -1 => None,
                above => Some(self.numbered(above)?),
            };
            let interfaces = interfaces.into_iter().map(|above| self.numbered(above));
            Definition {
                name,
                simple_name,
                kind,
                superclass,
                interfaces: interfaces.collect::<io::Result<_>>()?,
                index: None,
                is_java: true,
                is_record: false,
                members: Vec::new(),
                element: None,
                functional: functional.map_or_else(OnceLock::new, OnceLock::from),
            }
            .define()
        };
        Ok(class)
    }

    fn list(
        &mut self,
        class: Class,
        name: &str,
    ) -> io::Result<std::result::Result<Rc<[Method]>, String>> {
        let number = self.numbers.get(&class);
        let mut request = vec![b'M'];
        put_int(
            &mut request,
            *number.ok_or_else(|| invalid("unknown class"))?,
        );
        put_text(&mut request, name.encode_utf16());
        let process = self.running()?;
        if let Err(message) = process.request(&request, &mut io::stdout())? {
            return Ok(Err(message));
        }
        let mut found = Vec::new();
        for _ in 0..process.int()? {
            found.push(process.member()?);
        }
        let methods = found.into_iter().map(|found| self.method(found));
        Ok(Ok(methods.collect::<io::Result<Vec<_>>>()?.into()))
    }

    fn method(&mut self, (number, flags, params): (i32, u8, Vec<i32>)) -> io::Result<Method> {
        let params = params.into_iter().map(|param| self.numbered(param));
        Ok(Method {
            number,
            is_static: flags & 1 != 0,
            is_hidden: flags & 2 != 0,
            params: params.collect::<io::Result<_>>()?,
        })
    }

    fn find_property(
        &mut self,
        class: Class,
        name: &str,
        is_static: bool,
    ) -> io::Result<std::result::Result<Property, String>> {
        let number = self.numbers.get(&class);
        let mut request = vec![b'Q'];
        put_int(
            &mut request,
            *number.ok_or_else(|| invalid("unknown class"))?,
        );
        put_text(&mut request, name.encode_utf16());
        request.push(is_static.into());
        let process = self.running()?;
        if let Err(message) = process.request(&request, &mut io::stdout())? {
            return Ok(Err(message));
        }
        let getter = match process.byte()? {
            0 => None,
            _ => Some(process.member()?),
        };
        let field = match process.byte()? {
            0 => None,
            _ => Some((process.member()?, process.byte()? != 0)),
        };
        let setter = process.text()?.to_output();
        let is_final = matches!(field, Some((_, true)));
        let writer = field.map(|(field, _)| self.method(field)).transpose()?;
        Ok(Ok(Property {
            getter: getter.map(|getter| self.method(getter)).transpose()?,
            reader: writer.as_ref().map(|writer| Method {
                params: Vec::new(),
                ..*writer
            }),
            writer,
            is_final,
            setter: Some(setter).filter(|setter| !setter.is_empty()),
        }))
    }

    fn is_above(&mut self, above: i32, below: i32) -> io::Result<bool> {
        let mut request = vec![b'A'];
        put_int(&mut request, above);
        put_int(&mut request, below);
        let process = self.running()?;
        process.ask(&request, b'A', &mut io::stdout())?;
        Ok(process.byte()? != 0)
    }

    fn value(&mut self, heap: &mut Heap) -> io::Result<Value> {
        let process = self.running()?;
        Ok(match process.byte()? {
            b'n' => Value::Null,
            b'Z' => Value::Boolean(process.byte()? != 0),
            b'C' => Value::Character(u16::from_be_bytes(process.bytes()?)),
            b'B' => Value::Byte(i8::from_be_bytes(process.bytes()?)),
            b'S' => Value::Short(i16::from_be_bytes(process.bytes()?)),
            b'I' => Value::Integer(process.int()?),
            b'J' => Value::Long(i64::from_be_bytes(process.bytes()?)),
            b'F' => Value::Float(f32::from_be_bytes(process.bytes()?)),
            b'D' => Value::Double(f64::from_be_bytes(process.bytes()?)),
            b's' => heap.string(process.text()?),
            b'i' => heap.big_integer(process.big_integer()?),
            b'd' => {
                let scale = process.int()?;
                heap.big_decimal(BigDecimal::new(process.big_integer()?, scale))
            }
            b'c' => {
                let number = process.int()?;
                Value::Class(self.numbered(number)?)
            }
            b'o' => {
                let (number, class) = (process.int()?, process.int()?);
                let class = self.numbered(class)?;
                self.object(heap, number, class)?
            }
            b'p' => {
                let number = process.int()?;
                let closure = self.closures.get(number);
                closure.ok_or_else(|| invalid("unknown closure from Java"))?
            }
            _ => return Err(invalid("unknown value from Java")),
        })
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // Both fail if it has ended already.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Process {
    fn start(class_path: &OsStr) -> io::Result<Self> {
        let java = match env::var_os("JAVA_HOME").filter(|home| !home.is_empty()) {
            Some(home) => PathBuf::from(home).join("bin/java"),
            None => "java".into(),
        };
        let explain = |error: io::Error| {
            io::Error::new(
                error.kind(),
                format!("cannot start {}: {error}", java.display()),
            )
        };
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join("Bridge.class"), BRIDGE)?;
        let class_path = env::join_paths(
            std::iter::once(dir.path().to_owned()).chain(env::split_paths(class_path)),
        )
        .map_err(io::Error::other)?;
        let mut child = Command::new(&java)
            // Otherwise warnings of the JVM would mix with the answers.
            .arg("-XX:+DisplayVMOutputToStderr")
            // `Bridge.java` reads how collections are stored.
            .arg("--add-opens=java.base/java.util=ALL-UNNAMED")
            // Closures and Java code can call each other many times.
            .arg("-Xss16m")
            .arg("-cp")
            .arg(class_path)
            .arg("Bridge")
            .args(library_exceptions().map(Class::name))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(explain)?;
        let input = child.stdin.take().expect("the input is a pipe");
        let output = child.stdout.take().expect("the output is a pipe");
        let mut process = Self {
            child,
            input: Some(input),
            output: BufReader::new(output),
            answer: io::Cursor::default(),
        };
        // The directory can go once the class is loaded.
        let ready = process
            .receive(&mut io::stdout())
            .and_then(|()| process.byte());
        if !matches!(ready, Ok(b'R')) {
            let error = ready.err().unwrap_or_else(|| invalid("unknown answer"));
            let reason = process.explain(&error);
            let java = java.display();
            return Err(io::Error::other(format!(
                "cannot use {java}, which must be Java 17 or later ({reason})"
            )));
        }
        Ok(process)
    }

    /// Sends a request and reads up to the kind of the answer. Returns what is
    /// unsupported if Java refuses it.
    fn request(
        &mut self,
        request: &[u8],
        out: &mut dyn Write,
    ) -> io::Result<std::result::Result<u8, String>> {
        let input = self.input.as_mut().ok_or_else(|| invalid("no JVM"))?;
        input.write_all(request)?;
        self.receive(out)?;
        Ok(match self.byte()? {
            b'U' => Err(self.text()?.to_output()),
            kind => Ok(kind),
        })
    }

    /// Reads the next answer as a whole.
    fn receive(&mut self, out: &mut dyn Write) -> io::Result<()> {
        while !self.pass_on(out)? {}
        Ok(())
    }

    /// Reads an answer or something to print. Returns whether it was an answer.
    fn pass_on(&mut self, out: &mut dyn Write) -> io::Result<bool> {
        let mut head = [0; 5];
        self.output.read_exact(&mut head)?;
        let [kind, len @ ..] = head;
        let len = u32::from_be_bytes(len) as usize;
        let mut bytes = Vec::new();
        self.output
            .by_ref()
            .take(len as u64)
            .read_to_end(&mut bytes)?;
        if bytes.len() < len {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if kind == b'P' {
            // Java ignores errors when printing as well.
            let _ = out.write_all(&bytes);
            return Ok(false);
        }
        if kind == b'X' {
            let reason = String::from_utf8_lossy(&bytes).into_owned();
            return Err(io::Error::new(io::ErrorKind::Unsupported, reason));
        }
        self.answer = io::Cursor::new(bytes);
        Ok(true)
    }

    /// The same for requests that cannot throw.
    fn ask(&mut self, request: &[u8], expected: u8, out: &mut dyn Write) -> io::Result<()> {
        match self.request(request, out)?.map_err(io::Error::other)? {
            kind if kind == expected => Ok(()),
            _ => Err(invalid("unknown answer from Java")),
        }
    }

    /// What an error means for the JVM. Its output only ends together with it.
    fn explain(&mut self, error: &io::Error) -> String {
        if let io::ErrorKind::UnexpectedEof | io::ErrorKind::BrokenPipe = error.kind()
            && let Ok(status) = self.child.wait()
        {
            return format!("Java ended, {status}");
        }
        error.to_string()
    }

    fn bytes<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut bytes = [0; N];
        self.answer.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    fn byte(&mut self) -> io::Result<u8> {
        self.bytes().map(|[byte]| byte)
    }

    fn int(&mut self) -> io::Result<i32> {
        self.bytes().map(i32::from_be_bytes)
    }

    fn ints(&mut self) -> io::Result<Vec<i32>> {
        (0..self.int()?).map(|_| self.int()).collect()
    }

    /// The number, flags and parameters of a method or field.
    fn member(&mut self) -> io::Result<(i32, u8, Vec<i32>)> {
        Ok((self.int()?, self.byte()?, self.ints()?))
    }

    fn text(&mut self) -> io::Result<Text> {
        let mut bytes = vec![0; self.int()? as usize * 2];
        self.answer.read_exact(&mut bytes)?;
        let units = bytes.as_chunks().0.iter();
        Ok(Text::from_units(
            units.map(|unit| u16::from_be_bytes(*unit)),
        ))
    }

    fn big_integer(&mut self) -> io::Result<BigInt> {
        let digits = self.text()?.to_output();
        digits.parse().map_err(|_| invalid("not a number"))
    }
}
