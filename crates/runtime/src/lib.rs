//! Values, the heap, and the operations that follow the rules of Java and
//! Groovy.

mod class;
mod convert;
mod decimal;
mod fault;
mod float;
mod heap;
mod methods;
mod operators;
mod overload;
mod text;
mod value;

pub use class::Class;
pub use convert::{
    cast, cast_argument, convert_as, is_case, is_in, java_equals, java_hash, parse_number,
    to_number, widen_float,
};
pub use decimal::{BigDecimal, DecimalError};
pub use fault::{Fault, Result};
pub use float::{double_to_string, float_to_string};
pub use heap::{Handle, Heap};
pub use methods::{
    Signature, has_property, is_assignable, missing_function, missing_method, missing_property,
    missing_variable, script_accepts_call, script_has_method, script_has_property,
};
pub use operators::{
    Operator, binary, bit_not, compare, concatenate, equal, integer_divide, java_power, negate,
    plus_sign, step, to_double, to_int, to_long,
};
pub use overload::{Choice, choose};
pub use text::{Text, TextBuilder};
pub use value::{GString, Object, Value};
