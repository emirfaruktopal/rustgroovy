use std::ops::RangeInclusive;

use crate::set::Set;
use crate::{Assertion, Groups, Input, Regex, Step};

const UNSET: usize = usize::MAX;

/// What to restore before an alternative is tried.
enum Undo {
    /// Goes on at a step and a position.
    Go(usize, usize),
    Slot(usize, usize),
    Mark(usize, usize),
    /// Goes on at the step after a greedy repetition, with one character less
    /// each time down to the position `low`.
    Shorter {
        step: usize,
        low: usize,
        at: usize,
    },
    /// Goes on after a lazy repetition, with one character more each time.
    Longer {
        step: usize,
        at: usize,
        left: usize,
    },
}

struct Run<'a, I: ?Sized> {
    regex: &'a Regex,
    text: &'a I,
    /// Where the last match ended.
    last: usize,
    slots: Vec<usize>,
    marks: Vec<usize>,
}

/// Tries to match at each of these positions. The groups of an attempt are
/// not all forgotten, because Java keeps those in lookarounds.
pub(crate) fn run<I: Input + ?Sized>(
    regex: &Regex,
    text: &I,
    mut starts: RangeInclusive<usize>,
    last: usize,
    whole: bool,
) -> Option<Groups> {
    let mut run = Run {
        regex,
        text,
        last,
        slots: vec![UNSET; regex.groups * 2],
        marks: vec![UNSET; regex.marks],
    };
    let target = whole.then(|| text.units());
    let (start, end) = starts.find_map(|start| Some((start, run.steps(0, start, target)?)))?;
    run.slots[0] = start;
    run.slots[1] = end;
    Some(
        run.slots
            .chunks(2)
            .map(|slot| (slot[0] != UNSET && slot[1] != UNSET).then(|| (slot[0], slot[1])))
            .collect(),
    )
}

/// The character at a position and the position after it.
fn next<I: Input + ?Sized>(text: &I, at: usize) -> Option<(u32, usize)> {
    if at >= text.units() {
        return None;
    }
    let unit = u32::from(text.unit_at(at));
    if (0xd800..0xdc00).contains(&unit) && at + 1 < text.units() {
        let low = u32::from(text.unit_at(at + 1));
        if (0xdc00..0xe000).contains(&low) {
            return Some((0x10000 + ((unit - 0xd800) << 10) + (low - 0xdc00), at + 2));
        }
    }
    Some((unit, at + 1))
}

/// The character before a position and the position before it.
fn previous<I: Input + ?Sized>(text: &I, at: usize) -> Option<(u32, usize)> {
    let before = at.checked_sub(1)?;
    if before > 0
        && let Some((c, end)) = next(text, before - 1)
        && end == at
    {
        return Some((c, before - 1));
    }
    Some((text.unit_at(before).into(), before))
}

impl<I: Input + ?Sized> Run<'_, I> {
    /// Runs the program from a step until it is done, and returns where the
    /// match ends. If a target is given, the match has to end there.
    fn steps(&mut self, first: usize, start: usize, target: Option<usize>) -> Option<usize> {
        let program = &self.regex.program;
        let mut undo: Vec<Undo> = Vec::new();
        let (mut step, mut at) = (first, start);
        loop {
            let fits = match &program[step] {
                Step::Char(c) => match next(self.text, at) {
                    Some((found, end)) if found == *c => {
                        at = end;
                        step += 1;
                        true
                    }
                    _ => false,
                },
                Step::Set(set) => match next(self.text, at) {
                    Some((found, end)) if set.contains(found) => {
                        at = end;
                        step += 1;
                        true
                    }
                    _ => false,
                },
                Step::Split(a, b) => {
                    undo.push(Undo::Go(*b, at));
                    step = *a;
                    true
                }
                Step::Jump(to) => {
                    step = *to;
                    true
                }
                Step::Close { group, mark } => {
                    let slot = group * 2;
                    undo.push(Undo::Slot(slot, self.slots[slot]));
                    undo.push(Undo::Slot(slot + 1, self.slots[slot + 1]));
                    self.slots[slot] = self.marks[*mark];
                    self.slots[slot + 1] = at;
                    step += 1;
                    true
                }
                Step::Mark(mark) => {
                    undo.push(Undo::Mark(*mark, self.marks[*mark]));
                    self.marks[*mark] = at;
                    step += 1;
                    true
                }
                Step::ExitIfEmpty(mark, exit) => {
                    step = if self.marks[*mark] == at {
                        *exit
                    } else {
                        step + 1
                    };
                    true
                }
                Step::Repeat {
                    set,
                    min,
                    max,
                    lazy,
                } => {
                    let limit = if *lazy { *min } else { *max };
                    let (count, low, end) = self.repeat(set, at, *min, limit);
                    if count < *min {
                        false
                    } else {
                        step += 1;
                        if *lazy {
                            undo.push(Undo::Longer {
                                step,
                                at: end,
                                left: max - min,
                            });
                        } else if end > low {
                            undo.push(Undo::Shorter { step, low, at: end });
                        }
                        at = end;
                        true
                    }
                }
                Step::Assert(assertion) => {
                    step += 1;
                    self.holds(*assertion, at)
                }
                Step::Reference { group, ignore_case } => {
                    step += 1;
                    match self.reference(*group, *ignore_case, at) {
                        Some(end) => {
                            at = end;
                            true
                        }
                        None => false,
                    }
                }
                Step::Ahead { end, negative } => {
                    let found = self.steps(step + 1, at, None);
                    step = *end;
                    found.is_some() != *negative
                }
                Step::Behind {
                    end,
                    negative,
                    min,
                    max,
                } => {
                    let earliest = at.saturating_sub(*max);
                    let found = at.checked_sub(*min).is_some_and(|latest| {
                        (earliest..=latest)
                            .rev()
                            .any(|start| self.steps(step + 1, start, Some(at)).is_some())
                    });
                    step = *end;
                    found != *negative
                }
                Step::Atomic(end) => match self.steps(step + 1, at, None) {
                    Some(after) => {
                        step = *end;
                        at = after;
                        true
                    }
                    None => false,
                },
                Step::Done => {
                    if target.is_none_or(|target| target == at) {
                        return Some(at);
                    }
                    false
                }
            };
            if !fits {
                (step, at) = self.back(&mut undo)?;
            }
        }
    }

    /// Goes back to the last alternative.
    fn back(&mut self, undo: &mut Vec<Undo>) -> Option<(usize, usize)> {
        loop {
            match undo.pop()? {
                Undo::Go(step, at) => return Some((step, at)),
                Undo::Slot(slot, old) => self.slots[slot] = old,
                Undo::Mark(mark, old) => self.marks[mark] = old,
                Undo::Shorter { step, low, at } => {
                    let (_, at) = previous(self.text, at)?;
                    if at > low {
                        undo.push(Undo::Shorter { step, low, at });
                    }
                    return Some((step, at.max(low)));
                }
                Undo::Longer { step, at, left } => {
                    let Step::Repeat { set, .. } = &self.regex.program[step - 1] else {
                        unreachable!("only repetitions get longer")
                    };
                    if left > 0
                        && let Some((c, at)) = next(self.text, at)
                        && set.contains(c)
                    {
                        undo.push(Undo::Longer {
                            step,
                            at,
                            left: left - 1,
                        });
                        return Some((step, at));
                    }
                }
            }
        }
    }

    /// Matches a set up to `limit` times. Returns how often, and where the
    /// required part and the whole end.
    fn repeat(&self, set: &Set, at: usize, min: usize, limit: usize) -> (usize, usize, usize) {
        let (mut count, mut low, mut end) = (0, at, at);
        while count < limit
            && let Some((c, after)) = next(self.text, end)
            && set.contains(c)
        {
            count += 1;
            end = after;
            if count == min {
                low = end;
            }
        }
        (count, low, end)
    }

    fn reference(&self, group: usize, ignore_case: bool, at: usize) -> Option<usize> {
        let (start, end) = (self.slots[group * 2], self.slots[group * 2 + 1]);
        if start == UNSET || end == UNSET || at + (end - start) > self.text.units() {
            return None;
        }
        let lower = |unit: u16| match u8::try_from(unit) {
            Ok(byte) if ignore_case => byte.to_ascii_lowercase().into(),
            _ => unit,
        };
        let unit = |index| lower(self.text.unit_at(index));
        let same = (0..end - start).all(|i| unit(start + i) == unit(at + i));
        same.then(|| at + (end - start))
    }

    fn holds(&self, assertion: Assertion, at: usize) -> bool {
        let length = self.text.units();
        let unit = |index: usize| self.text.unit_at(index);
        let is_break = |unit: u16| matches!(unit, 0x0a | 0x0d | 0x85 | 0x2028 | 0x2029);
        // Between the two units of a Windows line break.
        let splits_break = at > 0 && at < length && unit(at - 1) == 0x0d && unit(at) == 0x0a;
        match assertion {
            Assertion::Start => at == 0,
            Assertion::End => at == length,
            Assertion::LastLineEnd => {
                at == length
                    || !splits_break
                        && (at + 1 == length && is_break(unit(at))
                            || at + 2 == length && unit(at) == 0x0d && unit(at + 1) == 0x0a)
            }
            Assertion::LineStart => {
                at == 0 || at < length && is_break(unit(at - 1)) && !splits_break
            }
            Assertion::LineEnd => at == length || is_break(unit(at)) && !splits_break,
            Assertion::WordBoundary => self.is_boundary(at),
            Assertion::NoWordBoundary => !self.is_boundary(at),
            Assertion::PreviousEnd => at == self.last,
        }
    }

    fn is_boundary(&self, at: usize) -> bool {
        let is_word = |unit: u16| {
            u8::try_from(unit).is_ok_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        };
        let before = at > 0 && is_word(self.text.unit_at(at - 1));
        let after = at < self.text.units() && is_word(self.text.unit_at(at));
        before != after
    }
}
