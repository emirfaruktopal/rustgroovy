use num_bigint::BigInt;

use crate::{BigDecimal, Class, DecimalError, Heap, Value};

/// Why a script stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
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
}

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

    /// The exception for a null receiver or operand.
    pub fn null_pointer(message: impl Into<String>) -> Box<Self> {
        Self::exception("java.lang.NullPointerException", message)
    }

    /// The exception for a conversion that is not possible.
    pub fn cast(heap: &Heap, value: Value, class: Class) -> Box<Self> {
        let target = class.name();
        let message = match value.class(heap) {
            None if class.is_primitive() && class != Class::PrimitiveBoolean => {
                let wrapper = class.boxed().name();
                format!("Cannot cast 'null' to class '{target}'. Try '{wrapper}' instead")
            }
            None => format!("Cannot cast 'null' to class '{target}'"),
            Some(from) => format!(
                "Cannot cast object '{}' with class '{}' to class '{target}'",
                value.to_text(heap).to_output(),
                from.name()
            ),
        };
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
