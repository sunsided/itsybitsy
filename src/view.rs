//! Borrowed bit sequences over ordinary integer memory.
//!
//! A [`View`] addresses any run of bits in a slice of integers, starting at any bit, without
//! copying. Three aliases name the kinds of borrow:
//!
//! | Alias | Borrow | Splits at |
//! |---|---|---|
//! | [`BitView`] | shared | any bit |
//! | [`BitViewMut`] | exclusive | element boundaries |
//! | [`BitViewCell`] | shared and writable, one thread | any bit |
//!
//! ```
//! use itsybitsy::{Msb0, prelude::*};
//!
//! let data = [0xAB_u8, 0xCD, 0xEF];
//! let field = data.view_bits::<Msb0>().slice(4..16);
//!
//! assert_eq!(field.load_be::<u16>(), 0xBCD);
//! ```

mod cell;
mod domain;
mod field;
mod memory;
mod mutable;
mod search;

use core::cell::Cell;
use core::fmt;
use core::marker::PhantomData;
use core::ops::{Bound, Range, RangeBounds};

pub use domain::{Domain, Partial};
pub use field::Field;
pub use memory::{Memory, MemoryMut};
pub use search::{Chunks, Windows};

use crate::expr::{impl_assign_operators, impl_operators};
use crate::order::{BitOrder, Lsb0};
use crate::source::{BitSink, BitSource, block_of};
use crate::store::BitStore;
use crate::word::{Block, WORD_BITS, Word, low_mask, words_for};

/// A run of bits inside borrowed memory `M`, numbered in order `O`.
///
/// Use it through the aliases [`BitView`], [`BitViewMut`] and [`BitViewCell`]. All queries
/// of [`BitOps`](crate::BitOps) work on it, and so do the expression operators.
#[derive(Clone, Copy)]
pub struct View<M, O = Lsb0> {
    /// The borrowed elements. The view starts in the first one unless it is empty.
    memory: M,
    /// Position of the first bit; less than the element width.
    start: usize,
    /// Number of bits in the view.
    len: usize,
    /// The bit order is only a type.
    order: PhantomData<O>,
}

/// A shared view of bits in a `[T]`. Copying it is cheap.
pub type BitView<'a, T, O = Lsb0> = View<&'a [T], O>;

/// An exclusive, writable view of bits in a `[T]`.
pub type BitViewMut<'a, T, O = Lsb0> = View<&'a mut [T], O>;

/// A shared, writable view of bits in a `[Cell<T>]`.
///
/// Several of them may write to the same element, so this view can be split at any bit. In
/// exchange it cannot leave its thread.
///
/// Operations that write to one view and read from another expect that the two do not
/// overlap.
pub type BitViewCell<'a, T, O = Lsb0> = View<&'a [Cell<T>], O>;

/// Creates views from integer slices and arrays.
pub trait ViewBits {
    /// The integer type of the memory.
    type Element: BitStore;

    /// Views all bits.
    fn view_bits<O: BitOrder>(&self) -> BitView<'_, Self::Element, O>;

    /// Views all bits for writing.
    fn view_bits_mut<O: BitOrder>(&mut self) -> BitViewMut<'_, Self::Element, O>;

    /// Views all bits for writing through several overlapping or adjacent views.
    fn view_bits_cell<O: BitOrder>(&mut self) -> BitViewCell<'_, Self::Element, O>;
}

impl<T: BitStore> ViewBits for [T] {
    type Element = T;

    #[inline]
    fn view_bits<O: BitOrder>(&self) -> BitView<'_, T, O> {
        View::new(self)
    }

    #[inline]
    fn view_bits_mut<O: BitOrder>(&mut self) -> BitViewMut<'_, T, O> {
        View::new(self)
    }

    #[inline]
    fn view_bits_cell<O: BitOrder>(&mut self) -> BitViewCell<'_, T, O> {
        View::new(Cell::from_mut(self).as_slice_of_cells())
    }
}

/// Resolves a range over `len` bits; panics if it is reversed or out of range.
#[inline]
#[track_caller]
pub(crate) fn resolve_range<R: RangeBounds<usize>>(range: &R, len: usize) -> Range<usize> {
    let start = match range.start_bound() {
        Bound::Included(&start) => start,
        Bound::Excluded(&start) => start.saturating_add(1),
        Bound::Unbounded => 0,
    };
    let end = match range.end_bound() {
        Bound::Included(&end) => end.saturating_add(1),
        Bound::Excluded(&end) => end,
        Bound::Unbounded => len,
    };

    assert!(start <= end && end <= len, "bit range out of range");

    start..end
}

impl<M: Memory, O: BitOrder> View<M, O> {
    /// Views all bits of `memory`.
    ///
    /// # Panics
    ///
    /// Panics if the number of bits does not fit in `usize`.
    #[must_use]
    #[inline]
    pub fn new(memory: M) -> Self {
        let len = memory
            .size()
            .checked_mul(M::Element::BITS)
            .expect("the number of bits fits in usize");

        Self {
            memory,
            start: 0,
            len,
            order: PhantomData,
        }
    }

    /// Assembles a view of `len` bits that begin at bit `start` of the first element.
    #[cfg(feature = "bitslice")]
    #[inline]
    pub(crate) fn from_parts(memory: M, start: usize, len: usize) -> Self {
        Self {
            memory,
            start,
            len,
            order: PhantomData,
        }
    }

    /// Returns the memory, the position of the first bit and the number of bits.
    #[cfg(feature = "bitslice")]
    #[inline]
    pub(crate) fn into_parts(self) -> (M, usize, usize) {
        (self.memory, self.start, self.len)
    }

    /// Returns the number of bits.
    #[must_use]
    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Tests whether the view has no bits.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Narrows the view to `range`, consuming it. Constant time.
    ///
    /// Shared views are `Copy`, so the original stays usable. For exclusive views see also
    /// [`slice_mut`](BitViewMut::slice_mut).
    ///
    /// # Panics
    ///
    /// Panics if the range is reversed or out of range.
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn slice<R: RangeBounds<usize>>(self, range: R) -> Self {
        let range = resolve_range(&range, self.len);
        let first = self.start + range.start;
        let last = self.start + range.end;
        let elements = first / M::Element::BITS..last.div_ceil(M::Element::BITS);

        // An empty range at an element boundary would otherwise end before it starts.
        let elements = elements.start.min(elements.end)..elements.end;

        Self {
            memory: self.memory.narrow(elements),
            start: first % M::Element::BITS,
            len: range.len(),
            order: PhantomData,
        }
    }

    /// Reads up to one word of bits starting at `position`. Bits past the end are arbitrary.
    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    pub(crate) fn load_word(&self, position: usize) -> Word {
        let bits = M::Element::BITS;
        let position = self.start + position;
        let mut index = position / bits;
        let offset = position % bits;
        let mut word = O::arrange(self.memory.read(index)).to_u64() >> offset;
        let mut filled = bits - offset;

        while filled < WORD_BITS {
            index += 1;

            if index == self.memory.size() {
                break;
            }

            word |= O::arrange(self.memory.read(index)).to_u64() << filled;
            filled += bits;
        }

        truncate(word)
    }

    /// Reads exactly `count` bits starting at `position`; `count` is at most [`WORD_BITS`].
    #[inline]
    pub(crate) fn load_bits(&self, position: usize, count: usize) -> Word {
        if count == 0 {
            return 0;
        }

        self.load_word(position) & low_mask(count)
    }

    /// Returns the backing words if the view starts at the first bit of a [`Word`] slice.
    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn plain_words(&self) -> Option<&[Word]> {
        if O::LSB_FIRST && self.start == 0 {
            self.memory.as_words()
        } else {
            None
        }
    }
}

/// Narrows an accumulator to a [`Word`].
#[inline]
const fn truncate(value: u64) -> Word {
    value as Word
}

impl<M: Memory, O: BitOrder> BitSource for View<M, O> {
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
        match self.plain_words() {
            Some(words) => words[index],
            None => self.load_word(index * WORD_BITS),
        }
    }

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn block(&self, index: usize) -> Block {
        if let Some(words) = self.plain_words() {
            return block_of(words, index);
        }

        let first = index * crate::BLOCK_WORDS;

        core::array::from_fn(|offset| self.load_word((first + offset) * WORD_BITS))
    }
}

impl<M: MemoryMut, O: BitOrder> BitSink for View<M, O> {
    #[inline]
    fn set_word(&mut self, index: usize, value: Word, mask: Word) {
        self.store_word(index * WORD_BITS, value, mask);
    }

    #[inline]
    fn as_words_mut(&mut self) -> Option<&mut [Word]> {
        // A partial last word may hold bits that belong to someone else.
        if !O::LSB_FIRST || self.start != 0 || !self.len.is_multiple_of(WORD_BITS) {
            return None;
        }

        let words = words_for(self.len);

        self.memory.as_words_mut().map(|all| &mut all[..words])
    }
}

impl<M: Memory, O: BitOrder> fmt::Debug for View<M, O> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt_bits(self, f)
    }
}

/// Writes a sequence as `[1, 0, 1]`.
pub(crate) fn fmt_bits<S: BitSource>(source: &S, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let bits = crate::iter::Bits::new(source);

    f.debug_list().entries(bits.map(u8::from)).finish()
}

impl<M: Memory, O: BitOrder, S: BitSource> PartialEq<S> for View<M, O> {
    /// Compares the bits; sequences of different lengths are not equal.
    #[inline]
    fn eq(&self, other: &S) -> bool {
        self.len == other.bit_len() && crate::BitOps::bits_eq(self, other)
    }
}

impl<M: Memory, O: BitOrder> Eq for View<M, O> {}

impl_operators!([M: Memory, O: BitOrder,] View<M, O>);
impl_operators!(['a, M: Memory, O: BitOrder,] &'a View<M, O>);
impl_assign_operators!([M: MemoryMut, O: BitOrder,] View<M, O>);
