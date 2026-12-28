//! Operations available on every bit sequence.

use crate::expr::{And, Not, Prefix, Xor};
use crate::iter::{Bits, Ones, Zeros};
use crate::kernel;
use crate::source::BitSource;
use crate::word::{WORD_BITS, bit_mask, check_index, select_in_word, word_mask, words_for};

/// Queries for every [`BitSource`]: containers, views and lazy expressions.
///
/// Unless noted otherwise, an operation makes one pass over the words, needs no memory, and
/// panics if it combines sequences of different lengths.
pub trait BitOps: BitSource {
    /// Returns the bit at `index`. Constant time.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    #[inline]
    #[track_caller]
    fn bit(&self, index: usize) -> bool {
        check_index(index, self.bit_len());

        self.word(index / WORD_BITS) & bit_mask(index) != 0
    }

    /// Returns the bit at `index`, or `None` if it is out of range. Constant time.
    #[inline]
    fn get(&self, index: usize) -> Option<bool> {
        (index < self.bit_len()).then(|| self.bit(index))
    }

    /// Counts the ones.
    #[inline]
    fn count_ones(&self) -> usize {
        kernel::count_ones(self)
    }

    /// Counts the zeros.
    #[inline]
    fn count_zeros(&self) -> usize {
        self.bit_len() - self.count_ones()
    }

    /// Tests whether at least one bit is set. Stops at the first block that has one.
    #[inline]
    fn any(&self) -> bool {
        kernel::any(self)
    }

    /// Tests whether every bit is set; true for an empty sequence. Stops early.
    #[inline]
    fn all(&self) -> bool {
        !kernel::any(Not::new(self))
    }

    /// Tests whether no bit is set; true for an empty sequence. Stops early.
    #[inline]
    fn none(&self) -> bool {
        !self.any()
    }

    /// Counts the positions set in both sequences.
    #[inline]
    #[track_caller]
    fn intersection_count<B: BitSource>(&self, other: B) -> usize {
        kernel::count_ones(And::new(self, other))
    }

    /// Counts the positions where the sequences differ.
    #[inline]
    #[track_caller]
    fn hamming_distance<B: BitSource>(&self, other: B) -> usize {
        kernel::count_ones(Xor::new(self, other))
    }

    /// Tests whether any position is set in both sequences. Stops early.
    #[inline]
    #[track_caller]
    fn intersects<B: BitSource>(&self, other: B) -> bool {
        kernel::any(And::new(self, other))
    }

    /// Tests whether no position is set in both sequences. Stops early.
    #[inline]
    #[track_caller]
    fn is_disjoint<B: BitSource>(&self, other: B) -> bool {
        !self.intersects(other)
    }

    /// Tests whether every set position is also set in `other`. Stops early.
    #[inline]
    #[track_caller]
    fn is_subset_of<B: BitSource>(&self, other: B) -> bool {
        !kernel::any(And::new(self, Not::new(other)))
    }

    /// Tests whether every position set in `other` is set here as well. Stops early.
    #[inline]
    #[track_caller]
    fn contains_all<B: BitSource>(&self, other: B) -> bool {
        other.is_subset_of(self)
    }

    /// Tests whether both sequences hold the same bits, whatever their types. Stops early.
    #[inline]
    #[track_caller]
    fn bits_eq<B: BitSource>(&self, other: B) -> bool {
        !kernel::any(Xor::new(self, other))
    }

    /// Iterates over the positions of set bits in ascending order.
    #[inline]
    fn iter_ones(&self) -> Ones<&Self> {
        Ones::new(self)
    }

    /// Iterates over the positions of cleared bits in ascending order.
    #[inline]
    fn iter_zeros(&self) -> Zeros<&Self> {
        Ones::new(Not::new(self))
    }

    /// Iterates over all bit values.
    #[inline]
    fn iter_bits(&self) -> Bits<&Self> {
        Bits::new(self)
    }

    /// Returns the position of the first set bit. Stops at the word that has it.
    #[inline]
    fn first_one(&self) -> Option<usize> {
        let bits = self.bit_len();

        (0..words_for(bits)).find_map(|index| {
            let word = self.word(index) & word_mask(bits, index);

            (word != 0).then(|| index * WORD_BITS + word.trailing_zeros() as usize)
        })
    }

    /// Returns the position of the last set bit. Stops at the word that has it.
    #[inline]
    fn last_one(&self) -> Option<usize> {
        let bits = self.bit_len();

        (0..words_for(bits)).rev().find_map(|index| {
            let word = self.word(index) & word_mask(bits, index);
            let high = WORD_BITS - 1;

            (word != 0).then(|| index * WORD_BITS + high - word.leading_zeros() as usize)
        })
    }

    /// Returns the position of the first cleared bit. Stops at the word that has it.
    #[inline]
    fn first_zero(&self) -> Option<usize> {
        Not::new(self).first_one()
    }

    /// Returns the position of the last cleared bit. Stops at the word that has it.
    #[inline]
    fn last_zero(&self) -> Option<usize> {
        Not::new(self).last_one()
    }

    /// Counts the ones before `index`. Scans the words before `index`.
    ///
    /// See the [`rank`](crate::rank) module for constant-time answers.
    ///
    /// # Panics
    ///
    /// Panics if `index` is greater than the length.
    #[inline]
    #[track_caller]
    fn rank1(&self, index: usize) -> usize {
        kernel::count_ones(Prefix::new(self, index))
    }

    /// Counts the zeros before `index`. Scans the words before `index`.
    ///
    /// # Panics
    ///
    /// Panics if `index` is greater than the length.
    #[inline]
    #[track_caller]
    fn rank0(&self, index: usize) -> usize {
        index - self.rank1(index)
    }

    /// Returns the position of the set bit that has `rank` set bits before it.
    ///
    /// `select1(0)` is the first set bit. Scans the words up to the result.
    #[inline]
    fn select1(&self, rank: usize) -> Option<usize> {
        let bits = self.bit_len();
        let mut rank = rank;

        for index in 0..words_for(bits) {
            let word = self.word(index) & word_mask(bits, index);
            let count = word.count_ones() as usize;

            if rank < count {
                return Some(index * WORD_BITS + select_in_word(word, narrow(rank)));
            }

            rank -= count;
        }

        None
    }

    /// Returns the position of the cleared bit that has `rank` cleared bits before it.
    ///
    /// `select0(0)` is the first cleared bit. Scans the words up to the result.
    #[inline]
    fn select0(&self, rank: usize) -> Option<usize> {
        Not::new(self).select1(rank)
    }

    /// Evaluates the sequence into `target`.
    ///
    /// # Panics
    ///
    /// Panics if the lengths differ.
    #[inline]
    #[track_caller]
    fn write_into<T: crate::BitSink + ?Sized>(&self, target: &mut T) {
        crate::BitOpsMut::assign(target, self);
    }

    /// Evaluates the sequence into a new [`BitVec`](crate::BitVec).
    #[cfg(feature = "alloc")]
    #[inline]
    #[must_use]
    fn to_bitvec(&self) -> crate::BitVec {
        crate::BitVec::from_source(self)
    }

    /// Encodes the sequence in the [interchange format](crate::format).
    #[cfg(feature = "alloc")]
    #[must_use]
    fn to_bytes(&self) -> alloc::vec::Vec<u8> {
        crate::format::encode_dense(self)
    }
}

impl<S: BitSource + ?Sized> BitOps for S {}

/// Converts a rank inside one word, which is below [`WORD_BITS`], to `u32`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "ranks inside a word are at most 64"
)]
#[inline]
pub(crate) const fn narrow(rank: usize) -> u32 {
    debug_assert!(rank < WORD_BITS);

    rank as u32
}
