//! Methods that Groovy adds to iterators and that return iterators.

use rustgroovy_runtime::{Class, Cursor, Derived, Host, Object, Result, Value, new_set};

use crate::callback::{is_closure, kept_items};
use crate::iterate::no_element;
use crate::sort::{sorted, unique};

/// Calls a method of an iterator, or returns `None` if it is not one of these.
pub(crate) fn call(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let closure = match args {
        [closure] if is_closure(host, *closure) => Some(*closure),
        _ => None,
    };
    let derived = match (name, args) {
        ("take", [Value::Integer(count)]) => Derived::Take(*count),
        ("drop", [Value::Integer(count)]) => {
            for _ in 0..*count {
                if !skip(host, receiver)? {
                    break;
                }
            }
            return Ok(Some(receiver));
        }
        ("tail", []) => {
            if !skip(host, receiver)? {
                return Err(no_element("Cannot access tail() for an empty Iterator"));
            }
            return Ok(Some(receiver));
        }
        ("init", []) => match Derived::init(host, receiver)? {
            Some(derived) => derived,
            None => return Err(no_element("Cannot access init() for an empty Iterator")),
        },
        ("dropRight", [Value::Integer(count)]) => match usize::try_from(*count) {
            Ok(count) if count > 0 => Derived::drop_right(host, receiver, count)?,
            _ => return Ok(Some(receiver)),
        },
        ("takeWhile", _) if let Some(closure) = closure => {
            Derived::take_while(host, receiver, closure)?
        }
        ("dropWhile", _) if let Some(closure) = closure => {
            Derived::drop_while(host, receiver, closure)?
        }
        ("withIndex" | "indexed", []) => Derived::Indexed(0, name == "indexed"),
        ("withIndex" | "indexed", [Value::Integer(offset)]) => {
            Derived::Indexed(*offset, name == "indexed")
        }
        ("toUnique", []) => {
            let seen = new_set(host, Class::TreeSet, &[])?;
            Derived::unique(host, receiver, seen)?
        }
        ("sort" | "toSorted" | "unique", _) if args.is_empty() || closure.is_some() => {
            let items = kept_items(host, receiver)?;
            let items = match name {
                "unique" => unique(host, &items, closure)?,
                _ => sorted(host, &items, closure)?,
            };
            let list = host.list(items);
            host.keep(list);
            return crate::instance::iterator(host, list).map(Some);
        }
        ("average", _) => {
            let items = kept_items(host, receiver)?;
            let list = host.list(items);
            host.keep(list);
            return host.invoke(list, name, args).map(Some);
        }
        ("toUnique" | "flatten" | "findIndexValues", _) => {
            return host.unsupported(&format!("the method Iterator.{name}()"));
        }
        _ => return Ok(None),
    };
    let cursor = Cursor::derived(receiver, derived);
    Ok(Some(host.heap_mut().allocate(Object::Iterator(cursor))))
}

/// Takes the next item of an iterator and returns whether there was one.
fn skip(host: &mut dyn Host, iterator: Value) -> Result<bool> {
    let mut cursor = Cursor::new(host, iterator)?;
    Ok(cursor.next(host)?.is_some())
}
