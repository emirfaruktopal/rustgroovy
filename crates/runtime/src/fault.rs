use num_bigint::BigInt;
use rustgroovy_diagnostics::{Diagnostic, Span};

use crate::{BigDecimal, Class, DecimalError, Heap, Host, Value, class_name, to_java_text};

/// Why a script stopped.
#[derive(Debug, Clone, PartialEq)]
pub enum Fault {
    /// Groovy throws this too.
    Exception {
        /// The full class name.
        class: &'static str,
        /// The message, if it has one.
        message: Option<String>,
    },
    /// Groovy can do this, but this implementation cannot.
    Unsupported(String),
    /// Either of them in a closure, where the place is known already.
    Located(Box<Diagnostic>),
    /// An exception that is a value already, and where it was thrown if that is
    /// known.
    Thrown(Value, Option<Span>),
}

/// Java numbers these classes.
pub(crate) const PROXY_CLASS: &str = "the class of an object made from a closure";

/// The result of an operation that can stop the script.
pub type Result<T> = std::result::Result<T, Box<Fault>>;

impl Fault {
    /// An exception with a message.
    pub fn exception(class: &'static str, message: impl Into<String>) -> Box<Self> {
        Box::new(Self::Exception {
            class,
            message: Some(message.into()),
        })
    }

    /// Something that is not implemented.
    pub fn unsupported(feature: impl Into<String>) -> Box<Self> {
        Box::new(Self::Unsupported(feature.into()))
    }

    pub(crate) fn arithmetic(message: &str) -> Box<Self> {
        Self::exception("java.lang.ArithmeticException", message)
    }

    /// An exception without a message.
    pub fn bare(class: &'static str) -> Box<Self> {
        Box::new(Self::Exception {
            class,
            message: None,
        })
    }

    /// The exception for a null receiver or operand.
    pub fn null_pointer(message: impl Into<String>) -> Box<Self> {
        Self::exception("java.lang.NullPointerException", message)
    }

    /// The exception for an argument that does not fit.
    pub fn illegal_argument(message: impl Into<String>) -> Box<Self> {
        Self::exception("java.lang.IllegalArgumentException", message)
    }

    /// The exception for an index that does not exist.
    pub fn out_of_bounds(message: impl Into<String>) -> Box<Self> {
        Self::exception("java.lang.IndexOutOfBoundsException", message)
    }

    /// The exception for a conversion that is not possible.
    pub fn cast(host: &mut dyn Host, value: Value, class: Class) -> Box<Self> {
        let target = class.name();
        let message = match value {
            Value::Null if class.is_primitive() && class != Class::PrimitiveBoolean => {
                let wrapper = class.boxed().name();
                format!("Cannot cast 'null' to class '{target}'. Try '{wrapper}' instead")
            }
            Value::Null => format!("Cannot cast 'null' to class '{target}'"),
            _ if value.as_proxy(host.heap()).is_some() => {
                return Self::unsupported(PROXY_CLASS);
            }
            _ => {
                let text = match to_java_text(host, value) {
                    Ok(text) => text.to_output(),
                    Err(fault) => return fault,
                };
                let from = class_name(host, value);
                format!("Cannot cast object '{text}' with class '{from}' to class '{target}'")
            }
        };
        Self::cast_message(message)
    }

    /// The exception for a conversion that is not possible, with this message.
    pub fn cast_message(message: String) -> Box<Self> {
        Self::exception(
            "org.codehaus.groovy.runtime.typehandling.GroovyCastException",
            message,
        )
    }

    /// The exception for text that is not a number.
    pub fn number_format(message: impl Into<String>) -> Box<Self> {
        Self::exception("java.lang.NumberFormatException", message)
    }
}

impl From<Box<Diagnostic>> for Box<Fault> {
    fn from(diagnostic: Box<Diagnostic>) -> Self {
        Box::new(Fault::Located(diagnostic))
    }
}

impl From<DecimalError> for Box<Fault> {
    fn from(error: DecimalError) -> Self {
        match error {
            DecimalError::Arithmetic(message) => Fault::arithmetic(message),
            DecimalError::TooLarge => Fault::unsupported("numbers with this many digits"),
        }
    }
}

/// Allocates the result of a calculation.
pub(crate) trait Allocate {
    fn allocate_in(self, heap: &mut Heap) -> Value;
}

impl Allocate for BigInt {
    fn allocate_in(self, heap: &mut Heap) -> Value {
        heap.big_integer(self)
    }
}

impl Allocate for BigDecimal {
    fn allocate_in(self, heap: &mut Heap) -> Value {
        heap.big_decimal(self)
    }
}
