//! Bit computation and bit addressing.
#![cfg_attr(not(feature = "std"), no_std)]

#[cfg(feature = "alloc")]
extern crate alloc;

// Not every target without compare-and-swap has 32-bit atomic loads and stores; these do.
#[cfg(any(target_has_atomic = "32", target_arch = "arm", target_arch = "riscv32"))]
pub mod atomic;
#[cfg(feature = "alloc")]
pub mod boxed;
pub mod effects;
pub mod expr;
pub mod iter;
mod kernel;
pub mod ops;
pub mod order;
#[cfg(feature = "alloc")]
pub mod rank;
pub mod register;
pub mod set;
pub mod source;
pub mod store;
#[cfg(feature = "alloc")]
pub mod vec;
pub mod view;
pub mod word;

#[cfg(any(target_has_atomic = "32", target_arch = "arm", target_arch = "riscv32"))]
pub use atomic::AtomicBitSet;
#[cfg(feature = "alloc")]
pub use boxed::BitBox;
pub use effects::BitOpsMut;
pub use ops::BitOps;
pub use order::{BitOrder, Lsb0, Msb0};
pub use register::Register;
pub use set::BitSet;
pub use source::{BitSink, BitSource};
pub use store::BitStore;
#[cfg(feature = "alloc")]
pub use vec::BitVec;
pub use view::{BitView, BitViewCell, BitViewMut, View, ViewBits};
pub use word::{BLOCK_BITS, BLOCK_WORDS, Block, WORD_BITS, Word, words_for};

/// The extension traits, for a glob import.
pub mod prelude {
    pub use crate::{BitOps, BitOpsMut, BitSource, ViewBits};
}
