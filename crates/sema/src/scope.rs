use rustgroovy_runtime::Class;

/// A local variable while its scope is open.
#[derive(Debug, Clone)]
pub(crate) struct Local {
    name: String,
    pub(crate) slot: usize,
    pub(crate) class: Class,
    /// Whether it cannot be assigned again.
    pub(crate) is_final: bool,
}

/// Something that `break` can leave.
#[derive(Debug, Clone)]
struct Breakable {
    label: Option<String>,
    is_loop: bool,
}

/// The local variables and loops around the code that is being resolved.
#[derive(Debug, Default)]
pub(crate) struct Scope {
    locals: Vec<Local>,
    breakables: Vec<Breakable>,
    slots: usize,
}

/// Marks where an inner scope starts.
pub(crate) struct Mark(usize);

impl Scope {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// The number of variables that can be in use at the same time.
    pub(crate) fn slots(&self) -> usize {
        self.slots
    }

    pub(crate) fn open(&self) -> Mark {
        Mark(self.locals.len())
    }

    /// Forgets the variables of an inner scope, so that their slots are free.
    pub(crate) fn close(&mut self, mark: &Mark) {
        self.locals.truncate(mark.0);
    }

    /// Adds a variable and returns its slot, or `None` if the name is in use.
    /// Groovy does not allow that in an inner scope either.
    pub(crate) fn declare(&mut self, name: &str, class: Class, is_final: bool) -> Option<usize> {
        if self.find(name).is_some() {
            return None;
        }
        let slot = self.locals.len();
        self.locals.push(Local {
            name: name.to_owned(),
            slot,
            class,
            is_final,
        });
        self.slots = self.slots.max(self.locals.len());
        Some(slot)
    }

    pub(crate) fn find(&self, name: &str) -> Option<&Local> {
        self.locals.iter().find(|local| local.name == name)
    }

    /// The name of the variable that has this slot now.
    pub(crate) fn name(&self, slot: usize) -> Option<String> {
        self.locals.get(slot).map(|local| local.name.clone())
    }

    pub(crate) fn enter(&mut self, label: Option<String>, is_loop: bool) {
        self.breakables.push(Breakable { label, is_loop });
    }

    pub(crate) fn leave(&mut self) {
        self.breakables.pop();
    }

    /// How many levels out the target of a `break` or `continue` is.
    pub(crate) fn level(&self, label: Option<&str>, needs_loop: bool) -> Option<usize> {
        self.breakables.iter().rev().position(|breakable| {
            (breakable.is_loop || !needs_loop)
                && label.is_none_or(|label| breakable.label.as_deref() == Some(label))
        })
    }
}
