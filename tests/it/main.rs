//! Behavioural tests against simple reference implementations.
#![cfg(feature = "alloc")]

mod bloom;
mod common;
mod dense;
mod embedded;
mod exhaustive;
mod format;
mod grid;
mod rank;
#[cfg(feature = "bitslice")]
mod slice;
mod sparse;
mod view;
