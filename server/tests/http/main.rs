//! HTTP-level tests of the server, through the router it ships. One test
//! program, so the harness is built once.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod dictionaries;
mod harness;
mod sync;
