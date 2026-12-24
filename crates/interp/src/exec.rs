use rustgroovy_diagnostics::Kind;
use rustgroovy_runtime::{Class, Fault, Instance, Object, Value, cast};
use rustgroovy_sema::hir::Variable;

use crate::{Interpreter, Result, default_value};

impl Interpreter<'_> {
    /// The exception that a fault stands for, as a value.
    pub(crate) fn exception(&mut self, fault: &Fault) -> Result<Value> {
        let (class, message) = match fault {
            Fault::Thrown(value, _) => return Ok(*value),
            Fault::Exception { class, message } => (*class, message.clone()),
            Fault::Located(diagnostic) => match diagnostic.kind() {
                Kind::Exception { class, message } => (class.as_str(), message.clone()),
                _ => unreachable!("only exceptions are caught"),
            },
            Fault::Unsupported(_) => unreachable!("only exceptions are caught"),
        };
        let Some(class) = Class::named(class) else {
            return Err(Fault::unsupported(format!("catching {class}")));
        };
        let property = match &message {
            Some(message) if class.name() == "groovy.lang.MissingPropertyException" => {
                self.name_in_message(message)
            }
            _ => None,
        };
        let message = match message {
            Some(message) => self.state.heap.string(message),
            None => Value::Null,
        };
        let object = Object::Instance(Box::new(Instance {
            class,
            fields: [message, Value::Null].into_iter().chain(property).collect(),
            captured: Default::default(),
        }));
        Ok(self.state.heap.allocate(object))
    }

    /// The name that a `MissingPropertyException` keeps after its message and
    /// cause. Groovy keeps none if its message starts in another way.
    pub(crate) fn name_in_message(&mut self, message: &str) -> Option<Value> {
        let rest = message
            .strip_prefix("No such property: ")
            .or_else(|| message.strip_prefix("Cannot get write-only property: "))?;
        let (name, _) = rest.split_once(" for class: ")?;
        Some(self.state.heap.string(name))
    }

    /// Gives a new variable its first value.
    pub(crate) fn declare_variable(
        &mut self,
        variable: Variable,
        value: Option<Value>,
    ) -> rustgroovy_runtime::Result<()> {
        let (slot, class, shared) = match variable {
            Variable::Local(slot, class) => (slot, class, false),
            Variable::Shared(slot, class) => (slot, class, true),
            Variable::Global(index) => {
                let mut fields = self.program.fields.iter();
                let value = value.unwrap_or(Value::Null);
                let value = match fields.find(|field| field.global == index) {
                    Some(field) => self.field_value(field.class, value)?,
                    None => value,
                };
                self.state.globals[index] = Some(value);
                return Ok(());
            }
            Variable::Field(..) | Variable::Static(..) => {
                return self.write(variable, value.unwrap_or(Value::Null));
            }
        };
        let value = match value {
            Some(value) => cast(self, value, class)?,
            None => default_value(class),
        };
        self.declare(slot, shared, value);
        Ok(())
    }
}

/// Whether a fault is something that this implementation cannot do, which no
/// `catch` or `finally` hides.
pub(crate) fn is_unsupported(fault: &Fault) -> bool {
    match fault {
        Fault::Unsupported(_) => true,
        Fault::Located(diagnostic) => matches!(diagnostic.kind(), Kind::Unsupported { .. }),
        _ => false,
    }
}
