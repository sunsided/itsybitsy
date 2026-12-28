//! Bit computation and bit addressing.
//!
//! This crate does two jobs. It computes on large collections of bits: counts, comparisons,
//! state transitions and arbitrary bitwise expressions, each in one pass and without
//! temporary memory. And it addresses bits in ordinary integer memory: slices and packed
//! integers at any bit offset, in either bit order.
//!
//! ```
//! # #[cfg(feature = "alloc")] {
//! use itsybitsy::{BitBox, prelude::*};
//!
//! let a = BitBox::from_members(1000, [1, 2, 500]);
//! let b = BitBox::from_members(1000, [2, 500, 999]);
//!
//! assert_eq!(a.intersection_count(&b), 2);
//! assert_eq!(a.hamming_distance(&b), 2);
//!
//! // Expressions are lazy. This runs as a single loop.
//! assert_eq!(((&a & &b) | !&b).count_ones(), 999);
//! # }
//! ```
//!
//! # Which type to use
//!
//! | Type | Holds | Storage |
//! |---|---|---|
//! | [`BitSet![N]`](struct@BitSet) | a set of integers below a constant | inline |
//! | [`BitBox`] | a set of integers below a limit chosen at run time | heap |
//! | [`BitVec`] | a sequence that grows and shrinks | heap |
//! | [`BitView`], [`BitViewMut`], [`BitViewCell`] | bits inside borrowed integers | borrowed |
//! | [`BitGrid`] | bits in two or more dimensions | heap |
//! | [`SparseBitSet`] | few or clustered `u32` integers | compressed, heap |
//! | [`BloomFilter`] | an approximate set of any hashable values | heap |
//! | [`CountingBloomFilter`] | the same with removal, in four times the memory | heap |
//! | [`AtomicBitSet![N]`](struct@AtomicBitSet) | a set shared between threads | inline |
//! | [`Register`] | bit fields of one integer | inline |
//!
//! Everything that holds a dense sequence implements [`BitSource`], and with it all queries
//! in [`BitOps`]. What can be written also has the operations in [`BitOpsMut`]. Import both
//! with the [`prelude`].
//!
//! ```mermaid
//! flowchart TD
//!     C[BitSet, BitBox, BitVec] --> S[BitSource]
//!     V[Views] --> S
//!     E[Lazy expressions] --> S
//!     S --> E
//!     S --> O[BitOps and BitOpsMut]
//!     O --> K[Block kernels]
//!     K --> P[Baseline]
//!     K --> A[AVX2]
//!     K --> X[AVX-512]
//! ```
//!
//! # Lengths
//!
//! Operations on two sequences panic if their lengths differ. This catches mixed-up
//! universes early and leaves no doubt about what `!` means.
//!
//! # Cost
//!
//! Each method documents its cost if it is not one pass over the words. A pass handles 512
//! bits per step. On `x86_64` with the `std` feature, passes over 1024 bits or more pick AVX2
//! or AVX-512 code at run time. The AVX-512 path passes its tests on CI
//! machines that support it, but its speed has not been measured.
//!
//! # Features
//!
//! | Feature | Default | Effect |
//! |---|---|---|
//! | `std` | yes | CPU detection at run time; enables `alloc` |
//! | `alloc` | yes | all types on the heap, rank indexes, the [interchange format](mod@format) |
//! | `rayon` | no | [parallel evaluation](parallel) |
//! | `serde` | no | `Serialize` and `Deserialize` |
//! | `bitslice` | no | experimental `&bits[3..17]`; undefined behaviour under Stacked Borrows |
#![cfg_attr(not(feature = "std"), no_std)]

#[cfg(feature = "alloc")]
extern crate alloc;

// Not every target without compare-and-swap has 32-bit atomic loads and stores; these do.
#[cfg(any(target_has_atomic = "32", target_arch = "arm", target_arch = "riscv32"))]
pub mod atomic;
#[cfg(feature = "alloc")]
pub mod bloom;
#[cfg(feature = "alloc")]
pub mod boxed;
pub mod effects;
pub mod expr;
#[cfg(feature = "alloc")]
pub mod format;
#[cfg(feature = "alloc")]
pub mod grid;
pub mod iter;
mod kernel;
pub mod ops;
pub mod order;
#[cfg(feature = "rayon")]
pub mod parallel;
#[cfg(kani)]
mod proofs;
#[cfg(feature = "alloc")]
pub mod rank;
pub mod register;
#[cfg(feature = "serde")]
mod serde;
pub mod set;
#[cfg(feature = "bitslice")]
pub mod slice;
pub mod source;
#[cfg(feature = "alloc")]
pub mod sparse;
pub mod store;
#[cfg(feature = "alloc")]
pub mod vec;
pub mod view;
pub mod word;

#[cfg(any(target_has_atomic = "32", target_arch = "arm", target_arch = "riscv32"))]
pub use atomic::AtomicBitSet;
#[cfg(feature = "alloc")]
pub use bloom::{BloomFilter, CountingBloomFilter};
#[cfg(feature = "alloc")]
pub use boxed::BitBox;
pub use effects::{BitOpsMut, OwnedBits};
#[cfg(feature = "alloc")]
pub use grid::BitGrid;
pub use ops::BitOps;
pub use order::{BitOrder, Lsb0, Msb0};
pub use register::Register;
pub use set::BitSet;
#[cfg(feature = "bitslice")]
pub use slice::BitSlice;
pub use source::{BitSink, BitSource};
#[cfg(feature = "alloc")]
pub use sparse::SparseBitSet;
pub use store::BitStore;
#[cfg(feature = "alloc")]
pub use vec::BitVec;
pub use view::{BitView, BitViewCell, BitViewMut, View, ViewBits};
pub use word::{BLOCK_BITS, BLOCK_WORDS, Block, WORD_BITS, Word, words_for};

/// Compiles the examples in the README.
#[cfg(all(doctest, feature = "alloc"))]
#[doc = include_str!("../README.md")]
struct Readme;

/// The extension traits, for a glob import.
pub mod prelude {
    #[cfg(feature = "rayon")]
    pub use crate::parallel::ParBitOps;
    pub use crate::{BitOps, BitOpsMut, BitSource, ViewBits};
}
