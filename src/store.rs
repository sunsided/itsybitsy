//! Integer types that memory views can address bit by bit.

use crate::word::Word;

/// Keeps the traits of this crate from being implemented elsewhere.
pub trait Sealed {}

/// An unsigned integer that can be the element type of a [`View`](crate::view::View).
///
/// Implemented for `u8`, `u16`, `u32`, `u64` and `usize`. This trait is sealed.
pub trait BitStore: Sealed + Copy + PartialEq + core::fmt::Debug + 'static {
    /// Number of bits in one element.
    const BITS: usize;

    /// Element without set bits.
    const ZERO: Self;

    /// Widens the element.
    fn to_u64(self) -> u64;

    /// Keeps the low bits of `value`.
    #[must_use]
    fn from_u64(value: u64) -> Self;

    /// Reverses the order of all bits.
    #[must_use]
    fn reversed(self) -> Self;

    /// Returns the slice unchanged when `Self` is [`Word`], which enables bulk reads.
    #[inline]
    #[must_use]
    fn as_words(_slice: &[Self]) -> Option<&[Word]> {
        None
    }

    /// Returns the slice unchanged when `Self` is [`Word`], which enables bulk writes.
    #[inline]
    #[must_use]
    fn as_words_mut(_slice: &mut [Self]) -> Option<&mut [Word]> {
        None
    }
}

/// Implements [`BitStore`] for integers; items in braces override the provided methods.
macro_rules! impl_store {
    ($($type:ty { $($extra:item)* })*) => {$(
        impl Sealed for $type {}

        impl BitStore for $type {
            const BITS: usize = <$type>::BITS as usize;
            const ZERO: Self = 0;

            #[inline]
            fn to_u64(self) -> u64 {
                self as u64
            }

            #[inline]
            fn from_u64(value: u64) -> Self {
                value as Self
            }

            #[inline]
            fn reversed(self) -> Self {
                self.reverse_bits()
            }

            $($extra)*
        }
    )*};
}

/// Implements [`BitStore`] for [`Word`] and for the other fixed-width integer that can be it.
macro_rules! impl_word_store {
    ($word:ty, $other:ty) => {
        impl_store! {
            $word {
                #[inline]
                fn as_words(slice: &[Self]) -> Option<&[Word]> {
                    Some(slice)
                }

                #[inline]
                fn as_words_mut(slice: &mut [Self]) -> Option<&mut [Word]> {
                    Some(slice)
                }
            }
            $other {}
        }
    };
}

/// Implementations whose conversions are plain integer casts.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_lossless,
    reason = "truncation is documented, and the macro covers wider and narrower types"
)]
mod casts {
    use super::{BitStore, Sealed, Word};

    impl_store! { u8 {} u16 {} usize {} }

    #[cfg(any(
        itsybitsy_word32,
        all(not(target_pointer_width = "64"), not(target_family = "wasm"))
    ))]
    impl_word_store!(u32, u64);

    #[cfg(not(any(
        itsybitsy_word32,
        all(not(target_pointer_width = "64"), not(target_family = "wasm"))
    )))]
    impl_word_store!(u64, u32);
}
