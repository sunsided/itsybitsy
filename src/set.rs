//! Fixed-capacity bit sets without heap allocation.

use core::fmt;
use core::ops::RangeBounds;

use crate::expr::{impl_assign_operators, impl_operators};
use crate::ops::BitOps;
use crate::source::{BitSink, BitSource, block_of};
use crate::view::{BitView, BitViewMut, View};
use crate::word::{
    Block, WORD_BITS, Word, bit_mask, check_index, check_lengths, clear_tail, words_for,
};

/// A set of the integers `0..BITS`, stored inline.
///
/// Write the type as `BitSet![128]`. Stable Rust cannot compute the number of words from the
/// number of bits inside a type, so the macro does it. A wrong word count written by hand
/// fails to compile.
///
/// All inherent methods except the conversions to views are `const fn`. Queries that combine sets come from
/// [`BitOps`]; `&`, `|`, `^` and `!` build [lazy expressions](crate::expr).
///
/// ```
/// use itsybitsy::{BitSet, prelude::*};
///
/// const RESERVED: BitSet![128] = {
///     let mut set = <BitSet![128]>::EMPTY;
///     set.insert(0);
///     set.insert(127);
///     set
/// };
///
/// let mut flags = RESERVED;
/// flags.insert(42);
/// flags.toggle(17);
/// flags.remove(0);
///
/// assert!(flags.contains(42));
/// assert!(flags.iter_ones().eq([17, 42, 127]));
/// assert_eq!(flags.intersection_count(&RESERVED), 1);
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct BitSet<const BITS: usize, const WORDS: usize> {
    /// Bit `i` is in word `i / WORD_BITS`. Bits from `BITS` on are always zero.
    words: [Word; WORDS],
}

/// Names the [`BitSet`](struct@crate::BitSet) type for a number of bits.
///
/// ```
/// use itsybitsy::BitSet;
///
/// struct Action {
///     requires: BitSet![200],
///     adds: BitSet![200],
/// }
/// # let _ = Action { requires: <BitSet![200]>::EMPTY, adds: <BitSet![200]>::EMPTY };
/// ```
#[macro_export]
macro_rules! BitSet {
    ($bits:expr) => {
        $crate::BitSet<{ $bits }, { $crate::words_for($bits) }>
    };
}

/// Builds a [`BitSet`](struct@crate::BitSet) from its size and members, also in constants.
///
/// ```
/// use itsybitsy::{BitSet, bitset};
///
/// const PRIMES: BitSet![16] = bitset![16; 2, 3, 5, 7, 11, 13];
///
/// assert_eq!(PRIMES.count_ones(), 6);
/// ```
#[macro_export]
macro_rules! bitset {
    ($bits:expr $(; $($index:expr),* $(,)?)?) => {{
        let set = <$crate::BitSet![$bits]>::EMPTY;
        $($(
            let mut set = set;
            set.insert($index);
        )*)?
        set
    }};
}

impl<const BITS: usize, const WORDS: usize> BitSet<BITS, WORDS> {
    /// Rejects a word count that does not match the number of bits.
    const CHECKED: () = assert!(
        WORDS == words_for(BITS),
        "write the type as BitSet![BITS] to get the right number of words"
    );

    /// The set without members.
    pub const EMPTY: Self = {
        let () = Self::CHECKED;

        Self { words: [0; WORDS] }
    };

    /// The set of all integers `0..BITS`.
    pub const FULL: Self = Self::from_words([Word::MAX; WORDS]);

    /// Creates an empty set.
    #[must_use]
    #[inline]
    pub const fn new() -> Self {
        Self::EMPTY
    }

    /// Creates a set from its words. Bits from `BITS` on are ignored.
    #[must_use]
    #[inline]
    pub const fn from_words(mut words: [Word; WORDS]) -> Self {
        let () = Self::CHECKED;
        clear_tail(&mut words, BITS);

        Self { words }
    }

    /// Evaluates a sequence of exactly `BITS` bits into a set.
    ///
    /// # Panics
    ///
    /// Panics if the length of `source` is not `BITS`.
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn from_source<S: BitSource>(source: S) -> Self {
        check_lengths(BITS, source.bit_len());

        Self::from_words(core::array::from_fn(|index| source.word(index)))
    }

    /// Returns the words that store the set.
    #[must_use]
    #[inline]
    pub const fn as_words(&self) -> &[Word; WORDS] {
        &self.words
    }

    /// Borrows the bits in `range` as a view. Constant time; pass `..` for all bits.
    ///
    /// # Panics
    ///
    /// Panics if the range is reversed or out of range.
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn slice<R: RangeBounds<usize>>(&self, range: R) -> BitView<'_, Word> {
        View::new(&self.words[..]).slice(..BITS).slice(range)
    }

    /// Borrows the bits in `range` for writing. Constant time; pass `..` for all bits.
    ///
    /// # Panics
    ///
    /// Panics if the range is reversed or out of range.
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn slice_mut<R: RangeBounds<usize>>(&mut self, range: R) -> BitViewMut<'_, Word> {
        View::new(&mut self.words[..]).slice(..BITS).slice(range)
    }

    /// Returns `BITS`, the number of integers the set can hold.
    #[must_use]
    #[inline]
    pub const fn capacity(&self) -> usize {
        BITS
    }

    /// Tests whether `index` is a member. Integers from `BITS` on never are.
    #[must_use]
    #[inline]
    pub const fn contains(&self, index: usize) -> bool {
        index < BITS && self.words[index / WORD_BITS] & bit_mask(index) != 0
    }

    /// Adds `index` and returns whether it was missing before.
    ///
    /// # Panics
    ///
    /// Panics if `index` is not below `BITS`.
    #[inline]
    #[track_caller]
    pub const fn insert(&mut self, index: usize) -> bool {
        check_index(index, BITS);
        let word = &mut self.words[index / WORD_BITS];
        let missing = *word & bit_mask(index) == 0;
        *word |= bit_mask(index);

        missing
    }

    /// Removes `index` and returns whether it was a member before.
    ///
    /// # Panics
    ///
    /// Panics if `index` is not below `BITS`.
    #[inline]
    #[track_caller]
    pub const fn remove(&mut self, index: usize) -> bool {
        check_index(index, BITS);
        let word = &mut self.words[index / WORD_BITS];
        let present = *word & bit_mask(index) != 0;
        *word &= !bit_mask(index);

        present
    }

    /// Adds `index` if it is missing, removes it otherwise, and returns the new membership.
    ///
    /// # Panics
    ///
    /// Panics if `index` is not below `BITS`.
    #[inline]
    #[track_caller]
    pub const fn toggle(&mut self, index: usize) -> bool {
        check_index(index, BITS);
        let word = &mut self.words[index / WORD_BITS];
        *word ^= bit_mask(index);

        *word & bit_mask(index) != 0
    }

    /// Adds or removes `index`.
    ///
    /// # Panics
    ///
    /// Panics if `index` is not below `BITS`.
    #[inline]
    #[track_caller]
    pub const fn set(&mut self, index: usize, member: bool) {
        if member {
            self.insert(index);
        } else {
            self.remove(index);
        }
    }

    /// Removes all members.
    #[inline]
    pub const fn clear(&mut self) {
        *self = Self::EMPTY;
    }

    /// Tests whether the set has no members.
    #[must_use]
    #[inline]
    pub const fn is_empty(&self) -> bool {
        let mut index = 0;

        while index < WORDS {
            if self.words[index] != 0 {
                return false;
            }

            index += 1;
        }

        true
    }

    /// Counts the members.
    ///
    /// Usable in constants. For sets of several thousand bits, [`BitOps::count_ones`] on
    /// `&set` can be faster because it picks SIMD code at run time.
    #[must_use]
    #[inline]
    pub const fn count_ones(&self) -> usize {
        let mut count = 0;
        let mut index = 0;

        while index < WORDS {
            count += self.words[index].count_ones() as usize;
            index += 1;
        }

        count
    }

    /// Returns the integers that are in at least one of the sets.
    #[must_use]
    #[inline]
    pub const fn union(mut self, other: &Self) -> Self {
        let mut index = 0;

        while index < WORDS {
            self.words[index] |= other.words[index];
            index += 1;
        }

        self
    }

    /// Returns the integers that are in both sets.
    #[must_use]
    #[inline]
    pub const fn intersection(mut self, other: &Self) -> Self {
        let mut index = 0;

        while index < WORDS {
            self.words[index] &= other.words[index];
            index += 1;
        }

        self
    }

    /// Returns the members of this set that are not in `other`.
    #[must_use]
    #[inline]
    pub const fn difference(mut self, other: &Self) -> Self {
        let mut index = 0;

        while index < WORDS {
            self.words[index] &= !other.words[index];
            index += 1;
        }

        self
    }

    /// Returns the integers that are in exactly one of the sets.
    #[must_use]
    #[inline]
    pub const fn symmetric_difference(mut self, other: &Self) -> Self {
        let mut index = 0;

        while index < WORDS {
            self.words[index] ^= other.words[index];
            index += 1;
        }

        self
    }

    /// Returns the integers below `BITS` that are not in the set.
    #[must_use]
    #[inline]
    pub const fn complement(self) -> Self {
        Self::FULL.difference(&self)
    }
}

impl<const BITS: usize, const WORDS: usize> Default for BitSet<BITS, WORDS> {
    #[inline]
    fn default() -> Self {
        Self::EMPTY
    }
}

impl<const BITS: usize, const WORDS: usize> fmt::Debug for BitSet<BITS, WORDS> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter_ones()).finish()
    }
}

impl<const BITS: usize, const WORDS: usize> Extend<usize> for BitSet<BITS, WORDS> {
    /// Adds all integers of `iter`. Panics if one is not below `BITS`.
    fn extend<I: IntoIterator<Item = usize>>(&mut self, iter: I) {
        for index in iter {
            self.insert(index);
        }
    }
}

impl<const BITS: usize, const WORDS: usize> FromIterator<usize> for BitSet<BITS, WORDS> {
    /// Collects integers into a set. Panics if one is not below `BITS`.
    fn from_iter<I: IntoIterator<Item = usize>>(iter: I) -> Self {
        let mut set = Self::EMPTY;
        set.extend(iter);

        set
    }
}

impl<const BITS: usize, const WORDS: usize> BitSource for BitSet<BITS, WORDS> {
    #[inline]
    fn bit_len(&self) -> usize {
        BITS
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

impl<const BITS: usize, const WORDS: usize> BitSink for BitSet<BITS, WORDS> {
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

impl_operators!([const BITS: usize, const WORDS: usize,] BitSet<BITS, WORDS>);
impl_operators!(['a, const BITS: usize, const WORDS: usize,] &'a BitSet<BITS, WORDS>);
impl_assign_operators!([const BITS: usize, const WORDS: usize,] BitSet<BITS, WORDS>);
