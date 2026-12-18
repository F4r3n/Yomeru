//! Readings the matchers find that the words around them rule out or
//! change.

mod asks;
mod copula;
mod misreads;
mod quote;
mod strays;
mod time;
mod volitional;

pub(crate) use misreads::drop_misreads;
pub(crate) use quote::quotes_at;
