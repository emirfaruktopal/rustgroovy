use std::rc::Rc;

use rustgroovy_regex::Regex;

use crate::{Class, Host, List, Matcher, Object, Text, Value};

impl Matcher {
    /// `text =~ pattern`
    pub fn new(pattern: Rc<Regex>, text: Text) -> Self {
        Self {
            pattern,
            text,
            groups: None,
            next: Some(0),
            last: 0,
        }
    }

    /// Forgets the last match.
    pub fn reset(&mut self) {
        self.groups = None;
        self.next = Some(0);
        self.last = 0;
    }

    /// Finds the next match.
    pub fn find(&mut self) -> bool {
        let found = self
            .next
            .and_then(|from| self.pattern.find(&self.text, from, self.last));
        self.remember(found)
    }

    /// Matches the whole text.
    pub fn matches(&mut self) -> bool {
        let found = self.pattern.matches(&self.text);
        self.remember(found)
    }

    /// Matches the beginning of the text.
    pub fn looking_at(&mut self) -> bool {
        let found = self.pattern.looking_at(&self.text);
        self.remember(found)
    }

    fn remember(&mut self, found: Option<Vec<Option<(usize, usize)>>>) -> bool {
        self.groups = found;
        if let Some(Some((start, end))) = self.groups.as_ref().and_then(|groups| groups.first()) {
            // An empty match must not be found again.
            self.last = *end;
            let next = end + usize::from(start == end);
            self.next = Some(next).filter(|next| *next <= self.text.len());
        }
        self.groups.is_some()
    }

    /// The text of a group of the last match.
    pub fn group(&self, index: usize) -> Option<Text> {
        let (start, end) = self.groups.as_ref()?.get(index).copied()??;
        Some(self.text.slice(start, end))
    }
}

impl dyn Host + '_ {
    /// The matcher behind a value.
    ///
    /// # Panics
    ///
    /// If the value is no matcher.
    pub fn matcher_mut(&mut self, value: Value) -> &mut Matcher {
        match self.heap_mut().object_mut(value) {
            Some(Object::Matcher(matcher)) => matcher,
            _ => panic!("not a matcher"),
        }
    }

    /// The last match as Groovy passes it to closures: a string, or a list if
    /// the pattern has groups.
    pub fn last_match(&mut self, matcher: Value) -> Value {
        let matcher = self.matcher_mut(matcher);
        let count = matcher.pattern.group_count();
        let groups: Vec<_> = (0..=count).map(|index| matcher.group(index)).collect();
        let mut items = Vec::with_capacity(groups.len());
        for group in groups {
            items.push(group.map_or(Value::Null, |text| self.string(text)));
        }
        if count == 0 {
            return items[0];
        }
        self.heap_mut().allocate(Object::List(List {
            class: Class::GroupList,
            items,
            changes: 0,
        }))
    }
}
