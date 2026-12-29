//! The spreadsheet itself: values, formulas, and edits. Nothing here knows about the UI.

pub(crate) mod arrays;
pub mod borders;
mod calendar;
mod cells;
pub(crate) mod closing;
pub mod curve;
pub mod date;
pub mod delimited;
mod distributions;
mod durations;
mod engineering;
pub mod eval;
pub(crate) mod everyday;
pub mod functions;
mod indirect;
mod indirection;
pub(crate) mod lambda;
mod maths;
pub(crate) use maths::{Line as LinearFit, line as linear_fit};
mod money;
pub mod numeral;
mod numeric;
pub mod parse;
pub mod pattern;
pub(crate) mod pivot;
mod probability;
mod ranges;
mod reference_ranges;
pub mod refs;
mod regex;
mod search;
mod series;
pub(crate) mod shape_arrays;
pub mod sheet;
mod statistics;
pub mod tailwind;
pub(crate) mod text_arrays;
mod totals;
pub mod trace;
mod units;
pub mod value;
mod words;
mod workdays;

#[cfg(test)]
mod tests;

pub use numeric::{NumericControl, NumericKind};
pub use refs::{Pos, Rect, Splice, col_name};
pub use sheet::{Calc, Cell, HAlign, Sheet, Style, TEXT_SIZE, Tint, VAlign};
pub use value::{Format, Value};
