//! `java.io.File` and the writer that `withWriter` gives its closure.

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::rc::Rc;

use rustgroovy_runtime::{Fault, Host, Object, Result, Text, Value, is_case, to_text};

use crate::callback::{is_closure, max_params};

/// `new File(path)`, `new File(parent, child)`, or `None` for other arguments.
pub fn new_file(host: &mut dyn Host, args: &[Value]) -> Result<Option<Value>> {
    let path = match *args {
        [path] if path.is_text(host.heap()) => normalized(&to_text(host, path)?.to_output()),
        [Value::Null] => return Err(Fault::null_pointer("null")),
        [parent, child] if child.is_text(host.heap()) => {
            let child = normalized(&to_text(host, child)?.to_output());
            let parent = match host.object(parent) {
                Some(Object::File(path)) => Some(path.to_string()),
                _ if parent.is_text(host.heap()) => Some(to_text(host, parent)?.to_output()),
                _ if parent == Value::Null => None,
                _ => return Ok(None),
            };
            match parent {
                None => child,
                Some(parent) => resolved(&normalized(&parent), &child),
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(allocate(host, path)))
}

fn allocate(host: &mut dyn Host, path: String) -> Value {
    host.heap_mut().allocate(Object::File(path.into()))
}

/// The path as Java keeps it: without repeated or trailing slashes.
// shortcut: Unix paths only; Windows needs its separators and drive letters.
fn normalized(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for letter in path.chars() {
        if !(letter == '/' && out.ends_with('/')) {
            out.push(letter);
        }
    }
    if out.len() > 1 && out.ends_with('/') {
        out.pop();
    }
    out
}

/// A child path under a parent, as `new File(parent, child)` joins them.
fn resolved(parent: &str, child: &str) -> String {
    let child = child.strip_prefix('/').unwrap_or(child);
    match (parent, child) {
        ("/", _) => format!("/{child}"),
        (_, "") => parent.to_owned(),
        _ => format!("{parent}/{child}"),
    }
}

fn parent_of(path: &str) -> Option<&str> {
    let prefix = usize::from(path.starts_with('/'));
    match path.rfind('/') {
        Some(at) if at >= prefix => Some(&path[..at]),
        _ if prefix > 0 && path.len() > prefix => Some("/"),
        _ => None,
    }
}

/// The path that Java resolves against the working directory.
fn absolute(path: &str) -> Result<String> {
    if path.starts_with('/') {
        return Ok(path.to_owned());
    }
    let dir = std::env::current_dir().map_err(|e| io_error("java.io.IOException", "", &e))?;
    let dir = dir.to_string_lossy();
    Ok(match path {
        "" => dir.into_owned(),
        _ => format!("{dir}/{path}"),
    })
}

/// A Java exception with the message that the operating system gives, such
/// as `a.txt (No such file or directory)`. Windows words that one differently,
/// but files follow the rules of Linux everywhere.
fn io_error(class: &'static str, path: &str, error: &io::Error) -> Box<Fault> {
    let message = error.to_string();
    let reason = match error.kind() {
        io::ErrorKind::NotFound => "No such file or directory",
        _ => message.split(" (os error").next().unwrap_or(&message),
    };
    match path {
        "" => Fault::exception(class, reason),
        _ => Fault::exception(class, format!("{path} ({reason})")),
    }
}

fn not_found(path: &str, error: &io::Error) -> Box<Fault> {
    io_error("java.io.FileNotFoundException", path, error)
}

fn read(path: &str) -> Result<String> {
    let mut file = fs::File::open(path).map_err(|e| not_found(path, &e))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|e| match e.raw_os_error() {
            // Java does not open directories.
            Some(21) => not_found(path, &e),
            _ => io_error("java.io.IOException", path, &e),
        })?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn write(path: &str, text: &str, append: bool) -> Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .append(append)
        .truncate(!append)
        .open(path)
        .map_err(|e| not_found(path, &e))?;
    file.write_all(text.as_bytes())
        .map_err(|e| io_error("java.io.IOException", path, &e))
}

/// The lines as `BufferedReader.readLine` splits them.
fn lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.find(['\r', '\n']).unwrap_or(rest.len());
        lines.push(&rest[..end]);
        rest = &rest[end..];
        rest = rest
            .strip_prefix("\r\n")
            .or_else(|| rest.strip_prefix(['\r', '\n']))
            .unwrap_or(rest);
    }
    lines
}

/// The text that `write` and `setText` accept, which Java needs to be there.
fn required_text(host: &mut dyn Host, value: Value) -> Result<Option<String>> {
    match value {
        Value::Null => Err(Fault::null_pointer(
            "Cannot invoke \"String.length()\" because \"str\" is null",
        )),
        _ if value.is_text(host.heap()) => Ok(Some(to_text(host, value)?.to_output())),
        _ => Ok(None),
    }
}

/// Calls a method on a `File`, or returns `None` if it is not supported.
pub(crate) fn call(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let Some(Object::File(path)) = host.object(receiver) else {
        return Ok(None);
    };
    let path: Rc<str> = path.clone();
    let text = |host: &mut dyn Host, text: &str| host.string(text);
    Ok(Some(match (name, args) {
        ("getName", []) => text(host, path.rsplit('/').next().unwrap_or(&path)),
        ("getPath" | "toString", []) => text(host, &path),
        ("getParent", []) => match parent_of(&path) {
            Some(parent) => text(host, parent),
            None => Value::Null,
        },
        ("getParentFile", []) => match parent_of(&path) {
            Some(parent) => allocate(host, parent.to_owned()),
            None => Value::Null,
        },
        ("getAbsolutePath", []) => text(host, &absolute(&path)?),
        ("getAbsoluteFile", []) => allocate(host, absolute(&path)?),
        ("isAbsolute", []) => Value::Boolean(path.starts_with('/')),
        ("exists", []) => Value::Boolean(Path::new(&*path).exists()),
        ("isFile", []) => Value::Boolean(Path::new(&*path).is_file()),
        ("isDirectory", []) => Value::Boolean(Path::new(&*path).is_dir()),
        ("length" | "size", []) => {
            let size = fs::metadata(&*path).map_or(0, |data| data.len());
            Value::Long(i64::try_from(size).unwrap_or(i64::MAX))
        }
        ("delete", []) => {
            let removed = match Path::new(&*path).is_dir() {
                true => fs::remove_dir(&*path),
                false => fs::remove_file(&*path),
            };
            Value::Boolean(removed.is_ok())
        }
        // Unlike Groovy, this does not empty directories behind symbolic links.
        ("deleteDir", []) => Value::Boolean(match Path::new(&*path) {
            path if !path.exists() => true,
            path => path.is_dir() && fs::remove_dir_all(path).is_ok(),
        }),
        ("renameTo", [to]) => {
            let to = match host.object(*to) {
                Some(Object::File(to)) => to.to_string(),
                _ if to.is_text(host.heap()) => normalized(&to_text(host, *to)?.to_output()),
                _ => return Ok(None),
            };
            Value::Boolean(fs::rename(&*path, to).is_ok())
        }
        ("createNewFile", []) => match fs::File::create_new(&*path) {
            Ok(_) => Value::Boolean(true),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Value::Boolean(false),
            Err(error) => return Err(io_error("java.io.IOException", "", &error)),
        },
        ("mkdir", []) => Value::Boolean(fs::create_dir(&*path).is_ok()),
        ("mkdirs", []) => {
            let made = !Path::new(&*path).exists() && fs::create_dir_all(&*path).is_ok();
            Value::Boolean(made)
        }
        ("getText", []) => text(host, &read(&path)?),
        ("readLines", []) => {
            let content = read(&path)?;
            let lines = lines(&content).into_iter().map(|line| host.string(line));
            let lines = lines.collect();
            host.list(lines)
        }
        ("eachLine", [closure]) if is_closure(host, *closure) => {
            each_line(host, &path, 1, *closure)?
        }
        ("eachLine", [Value::Integer(first), closure]) if is_closure(host, *closure) => {
            each_line(host, &path, *first, *closure)?
        }
        ("setText" | "write", [value]) => {
            let Some(value) = required_text(host, *value)? else {
                return Ok(None);
            };
            write(&path, &value, false)?;
            Value::Null
        }
        ("append" | "leftShift", [value]) => {
            let value = to_text(host, *value)?.to_output();
            write(&path, &value, true)?;
            if name == "append" {
                Value::Null
            } else {
                receiver
            }
        }
        ("withWriter" | "withWriterAppend", [closure]) if is_closure(host, *closure) => {
            with_writer(host, &path, *closure, name == "withWriterAppend")?
        }
        ("listFiles", []) => match children(&path) {
            Some(files) => {
                let files = files.into_iter().map(|file| allocate(host, file)).collect();
                host.list(files)
            }
            None => Value::Null,
        },
        ("eachFile" | "eachDir" | "eachFileRecurse" | "eachDirRecurse", [closure])
            if is_closure(host, *closure) =>
        {
            each_file(host, &path, name, None, *closure)?;
            Value::Null
        }
        ("eachFileMatch" | "eachDirMatch", [filter, closure]) if is_closure(host, *closure) => {
            each_file(host, &path, name, Some(*filter), *closure)?;
            Value::Null
        }
        ("compareTo", [other]) => match host.object(*other) {
            Some(Object::File(other)) => {
                Value::Integer(Text::from(&*path).java_compare(&Text::from(&**other)))
            }
            _ => return Ok(None),
        },
        _ => return Ok(None),
    }))
}

/// The paths in a directory, or `None` if it is none.
fn children(path: &str) -> Option<Vec<String>> {
    let entries = fs::read_dir(path).ok()?;
    let names = entries.filter_map(|entry| entry.ok());
    let names = names.map(|entry| entry.file_name().to_string_lossy().into_owned());
    Some(names.map(|name| resolved(path, &name)).collect())
}

/// Calls a closure with the files in a directory.
fn each_file(
    host: &mut dyn Host,
    path: &str,
    name: &str,
    filter: Option<Value>,
    closure: Value,
) -> Result<()> {
    let Some(files) = children(path) else {
        let absolute = absolute(path)?;
        if Path::new(path).exists() {
            return Err(Fault::illegal_argument(format!(
                "The provided File object is not a directory: {absolute}"
            )));
        }
        return Err(Fault::exception("java.io.FileNotFoundException", absolute));
    };
    for path in files {
        let is_dir = Path::new(&path).is_dir();
        if name.starts_with("eachDir") && !is_dir {
            continue;
        }
        if let Some(filter) = filter {
            let name = host.string(path.rsplit('/').next().unwrap_or(&path));
            host.keep(name);
            if !is_case(host, filter, name)? {
                continue;
            }
        }
        let file = allocate(host, path.clone());
        host.keep(file);
        host.call(closure, &[file])?;
        if is_dir && name.ends_with("Recurse") {
            each_file(host, &path, name, None, closure)?;
        }
    }
    Ok(())
}

fn each_line(host: &mut dyn Host, path: &str, first: i32, closure: Value) -> Result<Value> {
    let content = read(path)?;
    let with_number = max_params(host, closure) >= 2;
    let mut result = Value::Null;
    for (line, number) in lines(&content).into_iter().zip(first..) {
        let line = host.string(line);
        host.keep(line);
        result = match with_number {
            true => host.call(closure, &[line, Value::Integer(number)])?,
            false => host.call(closure, &[line])?,
        };
        host.keep(result);
    }
    Ok(result)
}

fn with_writer(host: &mut dyn Host, path: &Rc<str>, closure: Value, append: bool) -> Result<Value> {
    write(path, "", append)?;
    let writer = host.heap_mut().allocate(Object::Writer(Some(path.clone())));
    host.keep(writer);
    let result = host.call(closure, &[writer]);
    if let Some(Object::Writer(path)) = host.heap_mut().object_mut(writer) {
        path.take();
    }
    result
}

/// Calls a method on the writer of `withWriter`, or returns `None` if it is
/// not supported.
pub(crate) fn call_writer(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let added = match (name, args) {
        ("write", [value]) => match required_text(host, *value)? {
            Some(text) => text,
            None => return Ok(None),
        },
        ("leftShift" | "print", [value]) => to_text(host, *value)?.to_output(),
        ("writeLine", [value]) if value.is_text(host.heap()) => {
            to_text(host, *value)?.to_output() + "\n"
        }
        ("println", [value]) => to_text(host, *value)?.to_output() + "\n",
        ("println" | "newLine", []) => "\n".to_owned(),
        ("flush", []) => String::new(),
        ("close", []) => {
            if let Some(Object::Writer(path)) = host.heap_mut().object_mut(receiver) {
                path.take();
            }
            return Ok(Some(Value::Null));
        }
        _ => return Ok(None),
    };
    let Some(Object::Writer(Some(path))) = host.object(receiver) else {
        return Err(Fault::exception("java.io.IOException", "Stream closed"));
    };
    let path = path.clone();
    write(&path, &added, true)?;
    Ok(Some(if name == "leftShift" {
        receiver
    } else {
        Value::Null
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_normalized_and_split_as_in_java() {
        assert_eq!(normalized("a//b/"), "a/b");
        assert_eq!(normalized("/"), "/");
        assert_eq!(resolved("", "b"), "/b");
        assert_eq!(resolved("x", "/y"), "x/y");
        assert_eq!(parent_of("/a"), Some("/"));
        assert_eq!(parent_of("/"), None);
        assert_eq!(parent_of("a/b"), Some("a"));
        assert_eq!(parent_of("a"), None);
        assert_eq!(lines("a\r\nb\rc\n\nd"), ["a", "b", "c", "", "d"]);
        assert!(lines("").is_empty());
    }

    #[test]
    fn missing_files_have_the_same_message_on_every_system() {
        let windows = "The system cannot find the file specified. (os error 2)";
        let error = io::Error::new(io::ErrorKind::NotFound, windows);
        let Fault::Exception { class, message } = *not_found("a.txt", &error) else {
            panic!("a missing file is an exception");
        };
        assert_eq!(class, "java.io.FileNotFoundException");
        let expected = "a.txt (No such file or directory)";
        assert_eq!(message.as_deref(), Some(expected));
    }
}
