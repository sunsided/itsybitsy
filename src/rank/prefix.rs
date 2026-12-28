//! One absolute count per word.

use alloc::vec::Vec;

use super::{Target, check_position, last_at_most, position_in_word, rank_in_word};
use crate::source::BitSource;
use crate::word::{WORD_BITS, word_mask, words_for};

/// Rank index with one absolute count per word.
///
/// Rank reads one count and one word, which makes this the fastest strategy as long as the
/// counts, which are as large as the bits themselves, stay in the cache.
#[derive(Clone, Debug)]
pub struct PrefixRank<B> {
    /// The indexed bits.
    bits: B,
    /// Entry `i` counts the ones before word `i`; the last entry counts all ones.
    counts: Vec<usize>,
}

impl<B: BitSource> PrefixRank<B> {
    /// Indexes `bits` in one pass.
    #[must_use]
    pub fn new(bits: B) -> Self {
        let len = bits.bit_len();
        let words = words_for(len);
        let mut counts = Vec::with_capacity(words + 1);
        let mut total = 0;
        counts.push(0);

        for index in 0..words {
            total += (bits.word(index) & word_mask(len, index)).count_ones() as usize;
            counts.push(total);
        }

        Self { bits, counts }
    }

    /// Returns the indexed bits.
    #[must_use]
    #[inline]
    pub fn bits(&self) -> &B {
        &self.bits
    }

    /// Gives the indexed bits back.
    #[must_use]
    #[inline]
    pub fn into_bits(self) -> B {
        self.bits
    }

    /// Counts all ones. Constant time.
    #[must_use]
    #[inline]
    pub fn count_ones(&self) -> usize {
        self.counts[self.counts.len() - 1]
    }

    /// Counts the ones before `position`. Constant time.
    ///
    /// # Panics
    ///
    /// Panics if `position` is greater than the length.
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn rank1(&self, position: usize) -> usize {
        check_position(position, self.bits.bit_len());

        self.counts[position / WORD_BITS] + rank_in_word(&self.bits, position)
    }

    /// Counts the zeros before `position`. Constant time.
    ///
    /// # Panics
    ///
    /// Panics if `position` is greater than the length.
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn rank0(&self, position: usize) -> usize {
        position - self.rank1(position)
    }

    /// Finds the one that has `rank` ones before it. Logarithmic time.
    #[must_use]
    #[inline]
    pub fn select1(&self, rank: usize) -> Option<usize> {
        self.select(Target(true), rank)
    }

    /// Finds the zero that has `rank` zeros before it. Logarithmic time.
    #[must_use]
    #[inline]
    pub fn select0(&self, rank: usize) -> Option<usize> {
        self.select(Target(false), rank)
    }

    /// Finds the target bit that has `rank` target bits before it.
    fn select(&self, target: Target, rank: usize) -> Option<usize> {
        if rank >= target.count(self.count_ones(), self.bits.bit_len()) {
            return None;
        }

        let before = |word: usize| target.count(self.counts[word], word * WORD_BITS);
        let word = last_at_most(self.counts.len() - 1, rank, before);

        Some(position_in_word(
            &self.bits,
            word,
            target,
            rank - before(word),
        ))
    }
}
