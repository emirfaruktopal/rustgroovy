use std::cell::RefCell;
use std::collections::BTreeSet;

use rustgroovy_runtime::Class;

use crate::hir::Variable;

/// A local variable while its scope is open.
#[derive(Debug, Clone)]
pub(crate) struct Local {
    name: String,
    pub(crate) variable: Variable,
    /// Whether it cannot be assigned again.
    pub(crate) is_final: bool,
    /// Whether Groovy takes the value for an object despite a primitive type.
    pub(crate) is_object: bool,
}

/// Something that `break` can leave.
#[derive(Debug, Clone)]
struct Breakable {
    label: Option<String>,
    is_loop: bool,
    /// Whether this is a switch expression, which only `yield` can leave.
    is_value: bool,
}

/// The local variables and loops around the code that is being resolved.
#[derive(Debug, Clone, Default)]
pub(crate) struct Scope {
    locals: Vec<Local>,
    breakables: Vec<Breakable>,
    slots: usize,
    /// The names that closures inside of this code use.
    captured: BTreeSet<String>,
    /// The fields of the script that were declared before this code and
    /// around it, whose names no variable can have.
    pub(crate) fields: Vec<String>,
    /// Whether later code can use the variables outside of inner scopes. They
    /// can then be declared again, and all of them are shared, because later
    /// closures may need them.
    keeps_variables: bool,
    /// The number of open inner scopes.
    depth: usize,
    /// How many of the first variables can be hidden by others.
    hidden: usize,
    /// The slots of the variables that were found, while someone wants to know.
    uses: Option<RefCell<Vec<usize>>>,
}

/// Marks where an inner scope starts.
pub(crate) struct Mark(usize);

impl Scope {
    pub(crate) fn new(captured: &BTreeSet<String>) -> Self {
        Self {
            captured: captured.clone(),
            ..Self::default()
        }
    }

    /// A scope for other code at this place, which cannot see the variables.
    pub(crate) fn beside(&self) -> Self {
        Self {
            fields: self.fields.clone(),
            ..Self::new(&self.captured)
        }
    }

    pub(crate) fn keep_variables(&mut self) {
        self.keeps_variables = true;
    }

    /// Sets the names that closures in the next code use.
    pub(crate) fn expect_captured(&mut self, captured: &BTreeSet<String>) {
        self.captured.clone_from(captured);
    }

    /// Lets other variables hide those that exist now.
    pub(crate) fn hide_all(&mut self) {
        self.hidden = self.locals.len();
    }

    /// The number of variables that are visible now.
    pub(crate) fn len(&self) -> usize {
        self.locals.len()
    }

    /// The number of variables that can be in use at the same time.
    pub(crate) fn slots(&self) -> usize {
        self.slots
    }

    pub(crate) fn open(&mut self) -> Mark {
        self.depth += 1;
        Mark(self.locals.len())
    }

    /// Forgets the variables of an inner scope, so that their slots are free.
    pub(crate) fn close(&mut self, mark: &Mark) {
        self.locals.truncate(mark.0);
        self.depth -= 1;
    }

    /// Adds a variable, or returns `None` if the name is in use. Groovy does
    /// not allow that in an inner scope either.
    pub(crate) fn declare(&mut self, name: &str, class: Class, is_final: bool) -> Option<Variable> {
        if self.fields.iter().any(|field| field == name) {
            return None;
        }
        let stays = self.keeps_variables && self.depth == 0;
        let visible = self.locals[self.hidden..].iter();
        if !stays && visible.rev().any(|local| local.name == name) {
            return None;
        }
        let shared = stays || self.captured.contains(name);
        Some(self.add(name, class, is_final, shared))
    }

    /// Adds a variable even if the name is in use, and hides the other one.
    pub(crate) fn add(
        &mut self,
        name: &str,
        class: Class,
        is_final: bool,
        shared: bool,
    ) -> Variable {
        let slot = self.locals.len();
        let variable = if shared {
            Variable::Shared(slot, class)
        } else {
            Variable::Local(slot, class)
        };
        self.locals.push(Local {
            name: name.to_owned(),
            variable,
            is_final,
            is_object: false,
        });
        self.slots = self.slots.max(self.locals.len());
        variable
    }

    pub(crate) fn is_object(&self, slot: usize) -> bool {
        self.locals[slot].is_object
    }

    /// Marks the newest variable as one whose value Groovy takes for an object.
    pub(crate) fn mark_object(&mut self) {
        if let Some(local) = self.locals.last_mut() {
            local.is_object = true;
        }
    }

    /// Whether closures inside of this code use the name.
    pub(crate) fn is_captured(&self, name: &str) -> bool {
        self.captured.contains(name)
    }

    /// The variable with this name, which is then used.
    pub(crate) fn find(&self, name: &str) -> Option<&Local> {
        let slot = self.locals.iter().rposition(|local| local.name == name)?;
        self.note(slot);
        Some(&self.locals[slot])
    }

    /// The variable with this name, for a closure that may use it.
    pub(crate) fn find_captured(&self, name: &str) -> Option<&Local> {
        self.locals.iter().rev().find(|local| local.name == name)
    }

    /// Notes that a variable is used if someone wants to know.
    pub(crate) fn note(&self, slot: usize) {
        if let Some(uses) = &self.uses {
            let mut uses = uses.borrow_mut();
            if !uses.contains(&slot) {
                uses.push(slot);
            }
        }
    }

    /// Starts to note the used variables. Returns those noted for others.
    pub(crate) fn watch(&mut self) -> Option<RefCell<Vec<usize>>> {
        self.uses.replace(RefCell::default())
    }

    /// The slots of the variables that were used since `watch`, in the order of
    /// their first uses. Goes on with what `watch` returned.
    pub(crate) fn watched(&mut self, before: Option<RefCell<Vec<usize>>>) -> Vec<usize> {
        let uses = std::mem::replace(&mut self.uses, before);
        let uses = uses.unwrap_or_default().into_inner();
        for slot in &uses {
            self.note(*slot);
        }
        uses
    }

    /// The name of the variable that has this slot now.
    pub(crate) fn name(&self, slot: usize) -> Option<String> {
        self.locals.get(slot).map(|local| local.name.clone())
    }

    pub(crate) fn enter(&mut self, label: Option<String>, is_loop: bool) {
        self.breakables.push(Breakable {
            label,
            is_loop,
            is_value: false,
        });
    }

    /// Enters a switch expression.
    pub(crate) fn enter_value(&mut self) {
        self.breakables.push(Breakable {
            label: None,
            is_loop: false,
            is_value: true,
        });
    }

    /// How many levels out the closest switch expression is.
    pub(crate) fn value_level(&self) -> Option<usize> {
        let mut breakables = self.breakables.iter().rev();
        breakables.position(|breakable| breakable.is_value)
    }

    pub(crate) fn leave(&mut self) {
        self.breakables.pop();
    }

    /// How many levels out the target of a `break` or `continue` is.
    pub(crate) fn level(&self, label: Option<&str>, needs_loop: bool) -> Option<usize> {
        let mut breakables = self.breakables.iter().rev();
        let inside = breakables
            .by_ref()
            .take_while(|breakable| !breakable.is_value);
        inside.into_iter().position(|breakable| {
            (breakable.is_loop || !needs_loop)
                && label.is_none_or(|label| breakable.label.as_deref() == Some(label))
        })
    }
}
