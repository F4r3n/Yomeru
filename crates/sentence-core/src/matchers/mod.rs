//! The ways grammar points are found: text patterns, slots, conjugations
//! and the forms a word is read as.

mod conjugation;
pub(crate) use conjugation::{has_object, restore_plain};
mod read;
mod slot;
pub(crate) use slot::Slot;
mod text;
