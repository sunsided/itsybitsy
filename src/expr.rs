//! Lazy bitwise expressions.
//!
//! `&a & &b` does not compute anything. It builds an [`And`] that remembers both operands
//! and evaluates them word by word when a reduction or an assignment asks for it. An entire
//! expression therefore runs as one loop, without temporary bit vectors:
//!
//! ```
//! # #[cfg(feature = "alloc")] {
//! use itsybitsy::{bitvec, prelude::*};
//!
//! let a = bitvec![1, 1, 0, 0];
//! let b = bitvec![1, 0, 1, 0];
//! let c = bitvec![0, 0, 1, 1];
//!
//! assert_eq!(((&a & &b) | (&c & !&b)).count_ones(), 2);
//! # }
//! ```
//!
//! Operands must have equal lengths. That is checked once, when the expression is built.

use crate::source::BitSource;
use crate::word::{Block, Word, check_lengths};

/// Defines a lazy binary node.
///
/// The accessors are always inlined so that they inherit the caller's target features.
macro_rules! binary_node {
    ($(#[$doc:meta])* $name:ident, $op:tt, $assign:tt) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug)]
        #[must_use = "expressions are lazy and do nothing until they are evaluated"]
        pub struct $name<A, B> {
            /// Left operand.
            left: A,
            /// Right operand, as long as `left`.
            right: B,
        }

        impl<A: BitSource, B: BitSource> $name<A, B> {
            /// Combines two sequences of equal length.
            ///
            /// # Panics
            ///
            /// Panics if the lengths differ.
            #[inline]
            #[track_caller]
            pub fn new(left: A, right: B) -> Self {
                check_lengths(left.bit_len(), right.bit_len());

                Self { left, right }
            }
        }

        impl<A: BitSource, B: BitSource> BitSource for $name<A, B> {
            #[inline]
            fn bit_len(&self) -> usize {
                self.left.bit_len()
            }

            #[inline(always)]
            fn word(&self, index: usize) -> Word {
                self.left.word(index) $op self.right.word(index)
            }

            #[inline(always)]
            fn block(&self, index: usize) -> Block {
                let mut block = self.left.block(index);

                for (left, right) in block.iter_mut().zip(self.right.block(index)) {
                    *left $assign right;
                }

                block
            }
        }

        impl_operators!([A: BitSource, B: BitSource,] $name<A, B>);
    };
}

/// Implements the lazy `&`, `|`, `^` and `!` operators for a [`BitSource`].
macro_rules! impl_operators {
    ([$($generics:tt)*] $type:ty) => {
        impl<$($generics)* Rhs: $crate::BitSource> core::ops::BitAnd<Rhs> for $type {
            type Output = $crate::expr::And<Self, Rhs>;

            #[inline]
            #[track_caller]
            fn bitand(self, rhs: Rhs) -> Self::Output {
                $crate::expr::And::new(self, rhs)
            }
        }

        impl<$($generics)* Rhs: $crate::BitSource> core::ops::BitOr<Rhs> for $type {
            type Output = $crate::expr::Or<Self, Rhs>;

            #[inline]
            #[track_caller]
            fn bitor(self, rhs: Rhs) -> Self::Output {
                $crate::expr::Or::new(self, rhs)
            }
        }

        impl<$($generics)* Rhs: $crate::BitSource> core::ops::BitXor<Rhs> for $type {
            type Output = $crate::expr::Xor<Self, Rhs>;

            #[inline]
            #[track_caller]
            fn bitxor(self, rhs: Rhs) -> Self::Output {
                $crate::expr::Xor::new(self, rhs)
            }
        }

        impl<$($generics)*> core::ops::Not for $type {
            type Output = $crate::expr::Not<Self>;

            #[inline]
            fn not(self) -> Self::Output {
                $crate::expr::Not::new(self)
            }
        }
    };
}

/// Implements `&=`, `|=` and `^=` with any [`BitSource`] on the right.
macro_rules! impl_assign_operators {
    ([$($generics:tt)*] $type:ty) => {
        impl<$($generics)* Rhs: $crate::BitSource> core::ops::BitAndAssign<Rhs> for $type {
            #[inline]
            #[track_caller]
            fn bitand_assign(&mut self, rhs: Rhs) {
                $crate::BitOpsMut::combine(self, rhs, |old, new| old & new);
            }
        }

        impl<$($generics)* Rhs: $crate::BitSource> core::ops::BitOrAssign<Rhs> for $type {
            #[inline]
            #[track_caller]
            fn bitor_assign(&mut self, rhs: Rhs) {
                $crate::BitOpsMut::combine(self, rhs, |old, new| old | new);
            }
        }

        impl<$($generics)* Rhs: $crate::BitSource> core::ops::BitXorAssign<Rhs> for $type {
            #[inline]
            #[track_caller]
            fn bitxor_assign(&mut self, rhs: Rhs) {
                $crate::BitOpsMut::combine(self, rhs, |old, new| old ^ new);
            }
        }
    };
}

pub(crate) use {impl_assign_operators, impl_operators};

binary_node! {
    /// Bits set in both operands. Built by `&`.
    And, &, &=
}

binary_node! {
    /// Bits set in at least one operand. Built by `|`.
    Or, |, |=
}

binary_node! {
    /// Bits set in exactly one operand. Built by `^`.
    Xor, ^, ^=
}

/// Bits not set in the operand. Built by `!`.
#[derive(Clone, Copy, Debug)]
#[must_use = "expressions are lazy and do nothing until they are evaluated"]
pub struct Not<S> {
    /// The operand to negate.
    source: S,
}

impl<S: BitSource> Not<S> {
    /// Negates a sequence.
    #[inline]
    pub fn new(source: S) -> Self {
        Self { source }
    }
}

impl<S: BitSource> BitSource for Not<S> {
    #[inline]
    fn bit_len(&self) -> usize {
        self.source.bit_len()
    }

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn word(&self, index: usize) -> Word {
        !self.source.word(index)
    }

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn block(&self, index: usize) -> Block {
        self.source.block(index).map(|word| !word)
    }
}

impl_operators!([S: BitSource,] Not<S>);

/// The first `len` bits of a sequence.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Prefix<S> {
    /// The complete sequence.
    source: S,
    /// Number of bits to keep, at most the length of `source`.
    len: usize,
}

impl<S: BitSource> Prefix<S> {
    /// Limits `source` to its first `len` bits; panics if it is shorter than that.
    #[inline]
    #[track_caller]
    pub(crate) fn new(source: S, len: usize) -> Self {
        assert!(len <= source.bit_len(), "bit index out of range");

        Self { source, len }
    }
}

impl<S: BitSource> BitSource for Prefix<S> {
    #[inline]
    fn bit_len(&self) -> usize {
        self.len
    }

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn word(&self, index: usize) -> Word {
        self.source.word(index)
    }

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn block(&self, index: usize) -> Block {
        self.source.block(index)
    }
}

/// A sequence whose bits all have the same value.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Repeat {
    /// The value of each word: all zeros or all ones.
    word: Word,
    /// Number of bits.
    len: usize,
}

impl Repeat {
    /// Repeats `value` for `len` bits.
    #[inline]
    pub(crate) fn new(value: bool, len: usize) -> Self {
        Self {
            word: if value { Word::MAX } else { 0 },
            len,
        }
    }
}

impl BitSource for Repeat {
    #[inline]
    fn bit_len(&self) -> usize {
        self.len
    }

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn word(&self, _index: usize) -> Word {
        self.word
    }
}
