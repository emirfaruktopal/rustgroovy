//! Methods and properties of closures.

use rustgroovy_runtime::{Class, Closure, ClosureKind, Fault, Host, Object, Result, Table, Value};

use crate::callback::is_closure;

/// Where names are looked up first.
pub const OWNER_FIRST: i32 = 0;
/// See [`OWNER_FIRST`].
pub const DELEGATE_FIRST: i32 = 1;

fn closure(host: &dyn Host, value: Value) -> Option<Closure> {
    value.as_closure(host.heap()).cloned()
}

fn allocate(host: &mut dyn Host, closure: Closure) -> Value {
    host.heap_mut().allocate(Object::Closure(Box::new(closure)))
}

/// A closure that does something with the closures it wraps.
fn derived(host: &mut dyn Host, owner: Value, kind: ClosureKind, max_params: usize) -> Value {
    let (delegate, strategy, this) = closure(host, owner)
        .map_or((owner, 0, Value::Script), |inner| {
            (inner.delegate, inner.strategy, inner.this)
        });
    let derived = Closure {
        kind,
        owner,
        this,
        delegate,
        strategy,
        max_params,
    };
    allocate(host, derived)
}

/// A copy of a closure with its own delegate.
fn copy(host: &mut dyn Host, value: Value) -> Value {
    match closure(host, value) {
        Some(closure) => {
            let copy = allocate(host, closure);
            host.keep(copy);
            copy
        }
        None => value,
    }
}

/// `value.&name`
pub fn method_closure(host: &mut dyn Host, owner: Value, name: &str, max_params: usize) -> Value {
    allocate(
        host,
        Closure {
            kind: ClosureKind::Method(owner, name.into()),
            owner,
            this: owner,
            delegate: owner,
            strategy: OWNER_FIRST,
            max_params,
        },
    )
}

/// Calls a closure with a value as the delegate, for `with` and `tap`.
pub(crate) fn call_with(host: &mut dyn Host, value: Value, closure: Value) -> Result<Value> {
    call_delegated(host, closure, value, &[value])
}

/// Calls a copy of a closure that looks up names in `delegate` first.
pub(crate) fn call_delegated(
    host: &mut dyn Host,
    closure: Value,
    delegate: Value,
    args: &[Value],
) -> Result<Value> {
    let copy = copy(host, closure);
    set_delegate(host, copy, delegate);
    set_strategy(host, copy, DELEGATE_FIRST);
    host.call(copy, args)
}

fn set_delegate(host: &mut dyn Host, value: Value, delegate: Value) {
    let Some(Object::Closure(closure)) = host.heap_mut().object_mut(value) else {
        return;
    };
    closure.delegate = delegate;
    for inner in inner_closures(&closure.kind) {
        set_delegate(host, inner, delegate);
    }
}

fn set_strategy(host: &mut dyn Host, value: Value, strategy: i32) {
    let Some(Object::Closure(closure)) = host.heap_mut().object_mut(value) else {
        return;
    };
    closure.strategy = strategy;
    for inner in inner_closures(&closure.kind) {
        set_strategy(host, inner, strategy);
    }
}

/// The closures that share the delegate of a closure.
fn inner_closures(kind: &ClosureKind) -> Vec<Value> {
    match kind {
        ClosureKind::Curried { closure, .. } => vec![*closure],
        ClosureKind::Composed(first, second) => vec![*first, *second],
        _ => Vec::new(),
    }
}

/// Calls a method of a closure other than `call`, or returns `None` if it is
/// not implemented.
pub(crate) fn call(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let Some(this) = closure(host, receiver) else {
        return Ok(None);
    };
    let max_params = this.max_params;
    Ok(Some(match (name, args) {
        ("curry", args) => curry(host, receiver, args, 0)?,
        ("rcurry", args) => curry(host, receiver, args, -(args.len() as i32))?,
        ("ncurry", [Value::Integer(at), args @ ..]) if !args.is_empty() => {
            curry(host, receiver, args, *at)?
        }
        ("rightShift" | "leftShift", [other]) if is_closure(host, *other) => {
            let (first, second) = match name {
                "rightShift" => (receiver, *other),
                _ => (*other, receiver),
            };
            let (first, second) = (copy(host, first), copy(host, second));
            let max_params = crate::callback::max_params(host, first);
            derived(
                host,
                first,
                ClosureKind::Composed(first, second),
                max_params,
            )
        }
        ("leftShift", [arg]) => host.call(receiver, &[*arg])?,
        ("memoize", []) => {
            let results = host.heap_mut().map(Class::HashMap, Table::default());
            host.keep(results);
            let inner = copy(host, receiver);
            derived(
                host,
                inner,
                ClosureKind::Memoized(inner, results),
                max_params,
            )
        }
        ("trampoline", args) => {
            // The new closure runs the steps, so that they do not nest.
            let step = match this.kind {
                ClosureKind::Trampoline(step) => step,
                _ => receiver,
            };
            let inner = match args {
                [] => step,
                _ => curry(host, step, args, 0)?,
            };
            host.keep(inner);
            derived(host, inner, ClosureKind::Trampoline(inner), max_params)
        }
        ("clone", []) => copy(host, receiver),
        ("getOwner", []) => this.owner,
        ("getDelegate", []) => this.delegate,
        ("getResolveStrategy", []) => Value::Integer(this.strategy),
        ("getMaximumNumberOfParameters", []) => Value::Integer(max_params as i32),
        ("setDelegate", [delegate]) => {
            set_delegate(host, receiver, *delegate);
            Value::Null
        }
        ("setResolveStrategy", [Value::Integer(strategy)]) => {
            set_strategy(host, receiver, *strategy);
            Value::Null
        }
        ("rehydrate", [delegate, owner, this_object]) => {
            let copy = copy(host, receiver);
            if let Some(Object::Closure(closure)) = host.heap_mut().object_mut(copy) {
                closure.owner = *owner;
                closure.this = *this_object;
                closure.delegate = *delegate;
            }
            copy
        }
        _ => return Ok(None),
    }))
}

fn curry(host: &mut dyn Host, receiver: Value, args: &[Value], at: i32) -> Result<Value> {
    if args.is_empty() {
        return host.unsupported("currying without arguments");
    }
    let params = crate::callback::max_params(host, receiver) as i32;
    let count = args.len() as i32;
    let left = params - count;
    if left < 0 {
        return Err(Fault::illegal_argument(format!(
            "Can't curry {count} arguments for a closure with {params} parameters."
        )));
    }
    let range = if at < 0 { (-params, -count) } else { (0, left) };
    if at < range.0 || at > range.1 {
        return Err(Fault::illegal_argument(format!(
            "To curry {count} argument(s) expect index range {}..{} but found {at}",
            range.0, range.1
        )));
    }
    let inner = copy(host, receiver);
    let kind = ClosureKind::Curried {
        closure: inner,
        args: args.to_vec(),
        at,
    };
    Ok(derived(host, inner, kind, left as usize))
}

/// Reads a property that every closure has.
pub fn closure_property(host: &mut dyn Host, receiver: Value, name: &str) -> Result<Option<Value>> {
    let method = match name {
        "owner" => "getOwner",
        "delegate" => "getDelegate",
        "resolveStrategy" => "getResolveStrategy",
        "maximumNumberOfParameters" => "getMaximumNumberOfParameters",
        "thisObject" => return Ok(closure(host, receiver).map(|closure| closure.this)),
        "parameterTypes" | "directive" | "class" | "metaClass" => {
            return host.unsupported("this property of closures");
        }
        _ => {
            if let Some(this) = closure(host, receiver)
                && let (ClosureKind::Method(_, method), "method") = (&this.kind, name)
            {
                let method = method.to_string();
                return Ok(Some(host.string(method)));
            }
            return Ok(None);
        }
    };
    call(host, receiver, method, &[])
}

/// Writes a property that every closure has.
pub fn set_closure_property(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    value: Value,
) -> Result<bool> {
    match (name, value) {
        ("delegate", _) => set_delegate(host, receiver, value),
        ("resolveStrategy", Value::Integer(strategy)) => set_strategy(host, receiver, strategy),
        (
            "owner"
            | "thisObject"
            | "resolveStrategy"
            | "directive"
            | "parameterTypes"
            | "maximumNumberOfParameters"
            | "class"
            | "metaClass",
            _,
        ) => return host.unsupported("setting this property of a closure"),
        _ => return Ok(false),
    }
    Ok(true)
}
