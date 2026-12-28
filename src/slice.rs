//! Bit slices as ordinary references: `&bits[3..17]`.
//!
//! **Experimental, behind the `bitslice` feature.** [`BitSlice`] hides the position and
//! length of a bit sequence inside a slice reference, because `Index` and `Deref` can only
//! return references. The referenced value has size zero, yet the reference is used to reach
//! the memory behind it. Of the two aliasing models that Miri implements, Tree Borrows
//! accepts this and Stacked Borrows calls it undefined behaviour. Rust has not decided
//! yet which rules will apply. [`View::slice`] does the same job without that doubt.
//!
//! This is one of the two modules that use unsafe code. It only converts between references
//! and views; all operations are those of the views.
//!
//! ```
//! # #[cfg(feature = "alloc")] {
//! use itsybitsy::{BitSlice, bitvec, prelude::*};
//!
//! /// Works on any part of any bit vector.
//! fn parity(bits: &BitSlice) -> bool {
//!     bits.count_ones() % 2 == 1
//! }
//!
//! let mut bits = bitvec![1, 0, 1, 1, 0, 0, 1, 0];
//! assert!(parity(&bits[1..4]) != parity(&bits[2..7]));
//!
//! bits[4..].fill(true);
//! assert_eq!(bits[2..6].load_le::<u8>(), 0b1111);
//! # }
//! ```

use core::fmt;
use core::marker::PhantomData;
use core::ops::{
    Index, IndexMut, Range, RangeFrom, RangeFull, RangeInclusive, RangeTo, RangeToInclusive,
};
use core::ptr;

use crate::expr::{impl_assign_operators, impl_operators};
use crate::ops::BitOps;
use crate::order::{BitOrder, Lsb0};
use crate::set::BitSet;
use crate::source::{BitSink, BitSource};
use crate::store::BitStore;
use crate::view::{BitView, BitViewMut, Field, View, fmt_bits};
use crate::word::{Block, Word};

/// Bits in a `[T]`, starting at any bit; always used behind a reference.
///
/// Created by indexing with a range, by dereferencing a `BitVec` or `BitBox`, or from a view
/// with [`BitView::as_bitslice`] and [`BitViewMut::into_bitslice`]. It has at most
/// `usize::MAX / 8` bits. See the [module documentation](self) for its soundness status.
#[repr(transparent)]
pub struct BitSlice<T = Word, O = Lsb0> {
    /// The element type and the bit order exist only in the type.
    marker: PhantomData<(T, O)>,
    /// Never read. Its address is that of the byte offset of the first bit, and its length is
    /// the number of bits times 8 plus the position of the first bit in that byte.
    encoded: [()],
}

/// Where the bits of a [`BitSlice`] are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Location<T> {
    /// The element that has the first bit.
    pub(crate) memory: *const T,
    /// Position of the first bit in that element.
    pub(crate) start: usize,
    /// Number of bits.
    pub(crate) len: usize,
}

impl<T: BitStore> Location<T> {
    /// Fails to compile for elements with free address bits missing: `u64` on some 32-bit
    /// targets is aligned to 4 bytes only.
    const ALIGNED: () = assert!(
        align_of::<T>() == size_of::<T>(),
        "BitSlice needs elements that are aligned to their size"
    );

    /// Packs the location into the address and length of a slice.
    ///
    /// # Panics
    ///
    /// Panics if there are more than `usize::MAX / 8` bits.
    #[inline]
    #[track_caller]
    pub(crate) fn encode(self) -> *const [()] {
        let () = Self::ALIGNED;
        assert!(self.len <= usize::MAX >> 3, "too many bits for a BitSlice");
        let first = self.memory.cast::<()>().wrapping_byte_add(self.start / 8);

        ptr::slice_from_raw_parts(first, (self.len << 3) | (self.start % 8))
    }

    /// Reverses [`encode`](Self::encode).
    #[inline]
    pub(crate) fn decode(encoded: *const [()]) -> Self {
        let first = encoded.cast::<()>();
        let bytes = first.addr() % size_of::<T>();

        Self {
            memory: first.wrapping_byte_sub(bytes).cast(),
            start: bytes * 8 + encoded.len() % 8,
            len: encoded.len() >> 3,
        }
    }

    /// Returns the number of elements that hold the bits.
    #[inline]
    fn elements(self) -> usize {
        (self.start + self.len).div_ceil(T::BITS)
    }
}

impl<'a, T: BitStore, O: BitOrder> BitView<'a, T, O> {
    /// Turns the view into a reference to the same bits.
    ///
    /// # Panics
    ///
    /// Panics if the view has more than `usize::MAX / 8` bits.
    #[expect(unsafe_code, reason = "the location is encoded in the reference")]
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn as_bitslice(self) -> &'a BitSlice<T, O> {
        let (memory, start, len) = self.into_parts();
        let location = Location {
            memory: memory.as_ptr(),
            start,
            len,
        };
        debug_assert!(location.elements() <= memory.len());

        // SAFETY: the pointee has size zero and alignment 1, so any non-null pointer is valid
        // for it. The address lies inside or at the end of `memory`, which is not null.
        unsafe { &*(location.encode() as *const BitSlice<T, O>) }
    }
}

impl<'a, T: BitStore, O: BitOrder> BitViewMut<'a, T, O> {
    /// Turns the view into an exclusive reference to the same bits.
    ///
    /// # Panics
    ///
    /// Panics if the view has more than `usize::MAX / 8` bits.
    #[expect(unsafe_code, reason = "the location is encoded in the reference")]
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn into_bitslice(self) -> &'a mut BitSlice<T, O> {
        let (memory, start, len) = self.into_parts();
        let elements = memory.len();
        let location = Location {
            memory: memory.as_mut_ptr().cast_const(),
            start,
            len,
        };
        debug_assert!(location.elements() <= elements);

        // SAFETY: as in `as_bitslice`. The pointer comes from an exclusive borrow of the
        // memory for `'a`, which was consumed.
        unsafe { &mut *(location.encode().cast_mut() as *mut BitSlice<T, O>) }
    }
}

impl<T: BitStore, O: BitOrder> BitSlice<T, O> {
    /// Returns the bits as a view, which has all operations.
    #[expect(unsafe_code, reason = "the location is encoded in the reference")]
    #[must_use]
    #[inline]
    pub fn view(&self) -> BitView<'_, T, O> {
        let location = Location::<T>::decode(&raw const self.encoded);

        // SAFETY: references to `Self` are only made from views, whose memory has at least
        // `elements()` elements and is borrowed for as long as the reference.
        let memory = unsafe { core::slice::from_raw_parts(location.memory, location.elements()) };

        View::from_parts(memory, location.start, location.len)
    }

    /// Returns the bits as an exclusive view, which has all operations.
    #[expect(unsafe_code, reason = "the location is encoded in the reference")]
    #[must_use]
    #[inline]
    pub fn view_mut(&mut self) -> BitViewMut<'_, T, O> {
        let location = Location::<T>::decode(&raw mut self.encoded);
        let memory = location.memory.cast_mut();

        // SAFETY: as in `view`. Exclusive references are only made from exclusive views.
        let memory = unsafe { core::slice::from_raw_parts_mut(memory, location.elements()) };

        View::from_parts(memory, location.start, location.len)
    }

    /// Returns the number of bits.
    #[must_use]
    #[inline]
    pub fn len(&self) -> usize {
        self.encoded.len() >> 3
    }

    /// Tests whether the slice has no bits.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Writes the bit at `index`; see [`View::set`].
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    #[inline]
    #[track_caller]
    pub fn set(&mut self, index: usize, value: bool) {
        self.view_mut().set(index, value);
    }

    /// Loads an integer, first element least significant; see [`View::load_le`].
    ///
    /// # Panics
    ///
    /// Panics if the slice has more bits than `I`.
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn load_le<I: Field>(&self) -> I {
        self.view().load_le()
    }

    /// Loads an integer, first element most significant; see [`View::load_be`].
    ///
    /// # Panics
    ///
    /// Panics if the slice has more bits than `I`.
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn load_be<I: Field>(&self) -> I {
        self.view().load_be()
    }

    /// Stores an integer, first element least significant; see [`View::store_le`].
    ///
    /// # Panics
    ///
    /// Panics if the slice has more bits than `I`.
    #[inline]
    #[track_caller]
    pub fn store_le<I: Field>(&mut self, value: I) {
        self.view_mut().store_le(value);
    }

    /// Stores an integer, first element most significant; see [`View::store_be`].
    ///
    /// # Panics
    ///
    /// Panics if the slice has more bits than `I`.
    #[inline]
    #[track_caller]
    pub fn store_be<I: Field>(&mut self, value: I) {
        self.view_mut().store_be(value);
    }
}

impl<T: BitStore, O: BitOrder> BitSource for BitSlice<T, O> {
    #[inline]
    fn bit_len(&self) -> usize {
        self.len()
    }

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn word(&self, index: usize) -> Word {
        self.view().word(index)
    }

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn block(&self, index: usize) -> Block {
        self.view().block(index)
    }
}

impl<T: BitStore, O: BitOrder> BitSink for BitSlice<T, O> {
    #[inline]
    fn set_word(&mut self, index: usize, value: Word, mask: Word) {
        self.view_mut().set_word(index, value, mask);
    }
}

impl<T: BitStore, O: BitOrder> fmt::Debug for BitSlice<T, O> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt_bits(&self.view(), f)
    }
}

impl<T: BitStore, O: BitOrder> PartialEq for BitSlice<T, O> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.view() == other.view()
    }
}

impl<T: BitStore, O: BitOrder> Eq for BitSlice<T, O> {}

impl_operators!(['a, T: BitStore, O: BitOrder,] &'a BitSlice<T, O>);
impl_assign_operators!([T: BitStore, O: BitOrder,] BitSlice<T, O>);

impl<T: BitStore, O: BitOrder> Index<usize> for BitSlice<T, O> {
    type Output = bool;

    /// Returns the bit at `index`; panics if it is out of range.
    #[inline]
    #[track_caller]
    fn index(&self, index: usize) -> &bool {
        if self.bit(index) { &true } else { &false }
    }
}

/// Implements indexing with every kind of range.
///
/// One implementation for all `RangeBounds` would conflict with `Index<usize>`.
macro_rules! impl_range_index {
    ([$($generics:tt)*] $type:ty, $element:ty, $order:ty, $view:ident, $view_mut:ident) => {
        impl_range_index!(@each [$($generics)*] $type, $element, $order, $view, $view_mut,
            Range<usize>, RangeFrom<usize>, RangeTo<usize>, RangeFull,
            RangeInclusive<usize>, RangeToInclusive<usize>);
    };
    (@each $generics:tt $type:ty, $element:ty, $order:ty, $view:ident, $view_mut:ident,
        $($range:ty),*) => {
        $(impl_range_index!(@one $generics $type, $element, $order, $view, $view_mut, $range);)*
    };
    (@one [$($generics:tt)*] $type:ty, $element:ty, $order:ty, $view:ident, $view_mut:ident,
        $range:ty) => {
        impl<$($generics)*> Index<$range> for $type {
            type Output = BitSlice<$element, $order>;

            /// Borrows a range of bits; panics if it is reversed or out of range.
            #[inline]
            #[track_caller]
            fn index(&self, range: $range) -> &Self::Output {
                self.$view().slice(range).as_bitslice()
            }
        }

        impl<$($generics)*> IndexMut<$range> for $type {
            /// Borrows a range of bits; panics if it is reversed or out of range.
            #[inline]
            #[track_caller]
            fn index_mut(&mut self, range: $range) -> &mut Self::Output {
                self.$view_mut().slice(range).into_bitslice()
            }
        }
    };
}

impl_range_index!([T: BitStore, O: BitOrder] BitSlice<T, O>, T, O, view, view_mut);
impl_range_index!([const BITS: usize, const WORDS: usize] BitSet<BITS, WORDS>, Word, Lsb0, all_bits, all_bits_mut);

impl<const BITS: usize, const WORDS: usize> BitSet<BITS, WORDS> {
    /// Views all bits.
    #[inline]
    fn all_bits(&self) -> BitView<'_, Word> {
        self.slice(..)
    }

    /// Views all bits for writing.
    #[inline]
    fn all_bits_mut(&mut self) -> BitViewMut<'_, Word> {
        self.slice_mut(..)
    }
}

/// Indexing and dereferencing for the types on the heap.
#[cfg(feature = "alloc")]
mod owned {
    use core::ops::{Deref, DerefMut};

    use super::{
        BitSlice, Index, IndexMut, Lsb0, Range, RangeFrom, RangeFull, RangeInclusive, RangeTo,
        RangeToInclusive, Word,
    };
    use crate::{BitBox, BitVec};

    /// Implements dereferencing to a [`BitSlice`] and indexing with ranges.
    macro_rules! impl_owned {
        ($type:ty) => {
            impl Deref for $type {
                type Target = BitSlice;

                #[inline]
                fn deref(&self) -> &BitSlice {
                    self.slice(..).as_bitslice()
                }
            }

            impl DerefMut for $type {
                #[inline]
                fn deref_mut(&mut self) -> &mut BitSlice {
                    self.slice_mut(..).into_bitslice()
                }
            }

            impl_range_index!([] $type, Word, Lsb0, view, view_mut);
        };
    }

    impl_owned!(BitVec);
    impl_owned!(BitBox);
}
