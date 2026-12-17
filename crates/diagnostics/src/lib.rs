//! Types every stage shares to say where something is in the source, what is
//! wrong with it, and how a run ended.

mod diagnostic;
mod ending;
mod source;

pub use diagnostic::{Diagnostic, Kind};
pub use ending::Ending;
pub use source::{Position, SourceFile, Span};
