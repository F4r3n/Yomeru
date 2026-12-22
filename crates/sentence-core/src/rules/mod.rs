//! Readings the matchers find that the words around them rule out or
//! change.

mod asks;
mod casual;
mod copula;
mod misreads;
mod quote;
mod slots;
mod strays;
mod time;
mod volitional;

pub(crate) use casual::oh_no;
pub(crate) use misreads::drop_misreads;
pub(crate) use quote::quotes_at;
