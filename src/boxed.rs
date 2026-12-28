//! Heap-allocated bit sets with a capacity chosen at run time.

use alloc::boxed::Box;
use core::fmt;
use core::ops::RangeBounds;

use crate::expr::{impl_assign_operators, impl_operators};
use crate::ops::BitOps;
use crate::order::Lsb0;
use crate::source::{BitSink, BitSource, block_of};
use crate::vec::BitVec;
use crate::view::{BitView, BitViewMut, View};
use crate::word::{Block, WORD_BITS, Word, bit_mask, check_index};

/// A set of the integers `0..capacity`, stored on the heap.
///
/// The counterpart of [`BitSet`](struct@crate::BitSet) for capacities known only at run
/// time. The capacity never changes, so all sets over the same universe stay compatible.
///
/// ```
/// use itsybitsy::{BitBox, prelude::*};
///
/// let facts = 1000;
/// let mut state = BitBox::empty(facts);
/// state.insert(7);
/// state.insert(500);
///
/// let mut goal = BitBox::empty(facts);
/// goal.insert(500);
///
/// assert!(state.contains_all(&goal));
/// ```
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct BitBox {
    /// Exactly `words_for(capacity)` words. Bits from `capacity` on are always zero.
    words: Box<[Word]>,
    /// One more than the largest integer the set can hold.
    capacity: usize,
}

impl BitBox {
    /// Creates a set without members that can hold `0..capacity`.
    #[must_use]
    pub fn empty(capacity: usize) -> Self {
        BitVec::repeat(false, capacity).into()
    }

    /// Creates the set of all integers `0..capacity`.
    #[must_use]
    pub fn full(capacity: usize) -> Self {
        BitVec::repeat(true, capacity).into()
    }

    /// Creates a set that can hold `0..capacity` from its members.
    ///
    /// # Panics
    ///
    /// Panics if a member is not below `capacity`.
    #[must_use]
    #[track_caller]
    pub fn from_members<I: IntoIterator<Item = usize>>(capacity: usize, members: I) -> Self {
        let mut set = Self::empty(capacity);
        set.extend(members);

        set
    }

    /// Evaluates a sequence into a new set.
    #[must_use]
    pub fn from_source<S: BitSource>(source: S) -> Self {
        BitVec::from_source(source).into()
    }

    /// Returns one more than the largest integer the set can hold.
    #[must_use]
    #[inline]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Tests whether the set has no members.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.none()
    }

    /// Returns the words that store the set.
    #[must_use]
    #[inline]
    pub fn as_words(&self) -> &[Word] {
        &self.words
    }

    /// Returns the storage.
    #[must_use]
    #[inline]
    pub fn into_words(self) -> Box<[Word]> {
        self.words
    }

    /// Tests whether `index` is a member. Integers beyond the capacity never are.
    #[must_use]
    #[inline]
    pub fn contains(&self, index: usize) -> bool {
        index < self.capacity && self.words[index / WORD_BITS] & bit_mask(index) != 0
    }

    /// Adds `index` and returns whether it was missing before.
    ///
    /// # Panics
    ///
    /// Panics if `index` is not below the capacity.
    #[inline]
    #[track_caller]
    pub fn insert(&mut self, index: usize) -> bool {
        check_index(index, self.capacity);
        let word = &mut self.words[index / WORD_BITS];
        let missing = *word & bit_mask(index) == 0;
        *word |= bit_mask(index);

        missing
    }

    /// Removes `index` and returns whether it was a member before.
    ///
    /// # Panics
    ///
    /// Panics if `index` is not below the capacity.
    #[inline]
    #[track_caller]
    pub fn remove(&mut self, index: usize) -> bool {
        check_index(index, self.capacity);
        let word = &mut self.words[index / WORD_BITS];
        let present = *word & bit_mask(index) != 0;
        *word &= !bit_mask(index);

        present
    }

    /// Adds `index` if it is missing, removes it otherwise, and returns the new membership.
    ///
    /// # Panics
    ///
    /// Panics if `index` is not below the capacity.
    #[inline]
    #[track_caller]
    pub fn toggle(&mut self, index: usize) -> bool {
        check_index(index, self.capacity);
        let word = &mut self.words[index / WORD_BITS];
        *word ^= bit_mask(index);

        *word & bit_mask(index) != 0
    }

    /// Adds or removes `index`.
    ///
    /// # Panics
    ///
    /// Panics if `index` is not below the capacity.
    #[inline]
    #[track_caller]
    pub fn set(&mut self, index: usize, member: bool) {
        if member {
            self.insert(index);
        } else {
            self.remove(index);
        }
    }

    /// Removes all members.
    #[inline]
    pub fn clear(&mut self) {
        self.words.fill(0);
    }

    /// Borrows the bits in `range` as a view. Constant time; pass `..` for all bits.
    ///
    /// # Panics
    ///
    /// Panics if the range is reversed or out of range.
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn slice<R: RangeBounds<usize>>(&self, range: R) -> BitView<'_, Word, Lsb0> {
        View::new(&self.words[..])
            .slice(..self.capacity)
            .slice(range)
    }

    /// Borrows the bits in `range` for writing. Constant time; pass `..` for all bits.
    ///
    /// # Panics
    ///
    /// Panics if the range is reversed or out of range.
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn slice_mut<R: RangeBounds<usize>>(&mut self, range: R) -> BitViewMut<'_, Word, Lsb0> {
        View::new(&mut self.words[..])
            .slice(..self.capacity)
            .slice(range)
    }
}

impl From<BitVec> for BitBox {
    fn from(bits: BitVec) -> Self {
        let capacity = bits.len();

        Self {
            words: bits.into_words().into_boxed_slice(),
            capacity,
        }
    }
}

impl fmt::Debug for BitBox {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter_ones()).finish()
    }
}

impl Extend<usize> for BitBox {
    /// Adds all integers of `iter`. Panics if one is not below the capacity.
    fn extend<I: IntoIterator<Item = usize>>(&mut self, iter: I) {
        for index in iter {
            self.insert(index);
        }
    }
}

impl BitSource for BitBox {
    #[inline]
    fn bit_len(&self) -> usize {
        self.capacity
    }

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn word(&self, index: usize) -> Word {
        self.words[index]
    }

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn block(&self, index: usize) -> Block {
        block_of(&self.words, index)
    }
}

impl BitSink for BitBox {
    #[inline]
    fn set_word(&mut self, index: usize, value: Word, mask: Word) {
        let word = &mut self.words[index];
        *word = (*word & !mask) | (value & mask);
    }

    #[inline]
    fn as_words_mut(&mut self) -> Option<&mut [Word]> {
        Some(&mut self.words)
    }
}

impl_operators!(['a,] &'a BitBox);
impl_assign_operators!([] BitBox);
