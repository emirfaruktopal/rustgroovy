//! Sorting and finding duplicates.

use rustgroovy_runtime::{Class, Host, Result, Value, compare_any, equal};

use crate::callback::{max_params, order};

/// Lists below this length are sorted with exactly the comparisons of Java.
const SHORT: usize = 32;

/// Compares two items. A closure with one parameter returns what is compared.
fn compare_items(host: &mut dyn Host, closure: Option<Value>, a: Value, b: Value) -> Result<i32> {
    let Some(closure) = closure else {
        return compare_any(host, a, b);
    };
    if max_params(host, closure) != 1 {
        return order(host, closure, a, b);
    }
    let kept = host.kept();
    let a = host.call(closure, &[a])?;
    host.keep(a);
    let b = host.call(closure, &[b])?;
    host.keep(b);
    let order = compare_any(host, a, b);
    host.release(kept);
    order
}

/// Sorts items that are kept. Equal items stay in order.
pub(crate) fn sorted(
    host: &mut dyn Host,
    items: &[Value],
    closure: Option<Value>,
) -> Result<Vec<Value>> {
    let key = closure.filter(|closure| items.len() >= SHORT && max_params(host, *closure) == 1);
    let Some(closure) = key else {
        let pairs = items.iter().map(|item| (*item, *item)).collect();
        return sorted_pairs(host, closure, pairs);
    };
    // shortcut: Groovy calls the closure again for every comparison, in the
    // order of TimSort. Only a closure with side effects shows the difference.
    let mut pairs = Vec::with_capacity(items.len());
    for item in items {
        let key = host.call(closure, &[*item])?;
        host.keep(key);
        pairs.push((key, *item));
    }
    merge_sort(host, None, pairs)
}

/// Sorts pairs of a key and an item, which are kept, by the key.
pub(crate) fn sorted_pairs(
    host: &mut dyn Host,
    closure: Option<Value>,
    mut pairs: Vec<(Value, Value)>,
) -> Result<Vec<Value>> {
    if pairs.len() >= SHORT {
        return merge_sort(host, closure, pairs);
    }
    sort_short(host, closure, &mut pairs)?;
    Ok(pairs.into_iter().map(|(_, item)| item).collect())
}

fn sort_short(
    host: &mut dyn Host,
    closure: Option<Value>,
    items: &mut [(Value, Value)],
) -> Result<()> {
    if items.len() < 2 {
        return Ok(());
    }
    let descending = compare_items(host, closure, items[1].0, items[0].0)? < 0;
    let mut sorted = 2;
    while sorted < items.len() {
        let less = compare_items(host, closure, items[sorted].0, items[sorted - 1].0)? < 0;
        if less != descending {
            break;
        }
        sorted += 1;
    }
    if descending {
        items[..sorted].reverse();
    }
    for at in sorted..items.len() {
        let (mut low, mut high) = (0, at);
        while low < high {
            let middle = usize::midpoint(low, high);
            if compare_items(host, closure, items[at].0, items[middle].0)? < 0 {
                high = middle;
            } else {
                low = middle + 1;
            }
        }
        items[low..=at].rotate_right(1);
    }
    Ok(())
}

/// Sorts pairs of a key and an item by the key.
fn merge_sort(
    host: &mut dyn Host,
    closure: Option<Value>,
    mut pairs: Vec<(Value, Value)>,
) -> Result<Vec<Value>> {
    let mut width = 1;
    while width < pairs.len() {
        let mut merged = Vec::with_capacity(pairs.len());
        for run in pairs.chunks(width * 2) {
            let (mut left, mut right) = run.split_at(width.min(run.len()));
            while let ([a, ..], [b, ..]) = (left, right) {
                if compare_items(host, closure, b.0, a.0)? < 0 {
                    merged.push(*b);
                    right = &right[1..];
                } else {
                    merged.push(*a);
                    left = &left[1..];
                }
            }
            merged.extend_from_slice(left);
            merged.extend_from_slice(right);
        }
        pairs = merged;
        width *= 2;
    }
    Ok(pairs.into_iter().map(|(_, item)| item).collect())
}

/// The first of each group of equal items.
pub(crate) fn unique(
    host: &mut dyn Host,
    items: &[Value],
    closure: Option<Value>,
) -> Result<Vec<Value>> {
    let mut found: Vec<Value> = Vec::new();
    'items: for item in items {
        for other in &found {
            let same = match closure {
                None => equal(host, *item, *other)?,
                Some(closure) if max_params(host, closure) != 1 => {
                    order(host, closure, *item, *other)? == 0
                }
                Some(closure) => {
                    let kept = host.kept();
                    let a = host.call(closure, &[*item])?;
                    host.keep(a);
                    let b = host.call(closure, &[*other])?;
                    host.keep(b);
                    let comparable = |value: Value| value.is(host.heap(), Class::Comparable);
                    let same = if comparable(a) && comparable(b) {
                        compare_any(host, a, b)? == 0
                    } else {
                        equal(host, a, b)?
                    };
                    host.release(kept);
                    same
                }
            };
            if same {
                continue 'items;
            }
        }
        found.push(*item);
    }
    Ok(found)
}
