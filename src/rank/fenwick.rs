//! Rank and select on bits that change.

use alloc::vec::Vec;

use super::{Target, check_position, position_in_word, rank_in_word};
use crate::ops::BitOps;
use crate::source::BitSource;
use crate::vec::BitVec;
use crate::word::{BLOCK_BITS, BLOCK_WORDS, WORD_BITS};

/// Rank and select index over a [`BitVec`] whose bits can be changed.
///
/// A Fenwick tree over the counts of 512-bit blocks. Rank, select and updates take
/// logarithmic time. The length is fixed.
///
/// ```
/// use itsybitsy::{BitVec, rank::FenwickRank};
///
/// let mut index = FenwickRank::new(BitVec::zeros(10_000));
/// index.set(5, true);
/// index.set(9_000, true);
///
/// assert_eq!(index.rank1(9_000), 1);
/// assert_eq!(index.select1(1), Some(9_000));
/// ```
#[derive(Clone, Debug)]
pub struct FenwickRank {
    /// The indexed bits.
    bits: BitVec,
    /// Node `i` counts the ones in the `lowbit(i + 1)` blocks that end with block `i`.
    tree: Vec<usize>,
}

impl FenwickRank {
    /// Indexes `bits` in one pass.
    #[must_use]
    pub fn new(bits: BitVec) -> Self {
        let mut tree: Vec<usize> = bits
            .slice(..)
            .chunks(BLOCK_BITS)
            .map(|block| block.count_ones())
            .collect();

        for node in 0..tree.len() {
            let parent = node | (node + 1);

            if parent < tree.len() {
                tree[parent] += tree[node];
            }
        }

        Self { bits, tree }
    }

    /// Returns the indexed bits.
    #[must_use]
    #[inline]
    pub fn bits(&self) -> &BitVec {
        &self.bits
    }

    /// Gives the indexed bits back.
    #[must_use]
    #[inline]
    pub fn into_bits(self) -> BitVec {
        self.bits
    }

    /// Writes the bit at `index` and returns its old value. Logarithmic time.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    #[track_caller]
    pub fn set(&mut self, index: usize, bit: bool) -> bool {
        let old = self.bits.bit(index);

        if old != bit {
            self.bits.set(index, bit);
            self.adjust(index / BLOCK_BITS, bit);
        }

        old
    }

    /// Adds one to the count of `block`, or subtracts one.
    fn adjust(&mut self, block: usize, increase: bool) {
        let mut node = block;

        while let Some(count) = self.tree.get_mut(node) {
            if increase {
                *count += 1;
            } else {
                *count -= 1;
            }

            node |= node + 1;
        }
    }

    /// Counts the ones in the first `blocks` blocks.
    fn before_block(&self, blocks: usize) -> usize {
        let mut end = blocks;
        let mut count = 0;

        while end > 0 {
            count += self.tree[end - 1];
            end &= end - 1;
        }

        count
    }

    /// Counts all ones. Logarithmic time.
    #[must_use]
    pub fn count_ones(&self) -> usize {
        self.before_block(self.tree.len())
    }

    /// Counts the ones before `position`. Logarithmic time.
    ///
    /// # Panics
    ///
    /// Panics if `position` is greater than the length.
    #[must_use]
    #[track_caller]
    pub fn rank1(&self, position: usize) -> usize {
        check_position(position, self.bits.len());
        let block = position / BLOCK_BITS;
        let words = block * BLOCK_WORDS..position / WORD_BITS;
        let in_block: usize = words
            .map(|index| self.bits.word(index).count_ones() as usize)
            .sum();

        self.before_block(block) + in_block + rank_in_word(&self.bits, position)
    }

    /// Counts the zeros before `position`. Logarithmic time.
    ///
    /// # Panics
    ///
    /// Panics if `position` is greater than the length.
    #[must_use]
    #[track_caller]
    pub fn rank0(&self, position: usize) -> usize {
        position - self.rank1(position)
    }

    /// Finds the one that has `rank` ones before it. Logarithmic time.
    #[must_use]
    pub fn select1(&self, rank: usize) -> Option<usize> {
        self.select(Target(true), rank)
    }

    /// Finds the zero that has `rank` zeros before it. Logarithmic time.
    #[must_use]
    pub fn select0(&self, rank: usize) -> Option<usize> {
        self.select(Target(false), rank)
    }

    /// Finds the target bit that has `rank` target bits before it.
    fn select(&self, target: Target, rank: usize) -> Option<usize> {
        let (block, mut rank) = self.descend(target, rank);

        for index in block * BLOCK_WORDS..self.bits.as_words().len() {
            let count = target.word(&self.bits, index).count_ones() as usize;

            if rank < count {
                return Some(position_in_word(&self.bits, index, target, rank));
            }

            rank -= count;
        }

        None
    }

    /// Finds the last block with at most `rank` target bits before it.
    ///
    /// Returns the block and the rank that is left inside it. The block is one past the end
    /// if there are not enough target bits.
    fn descend(&self, target: Target, rank: usize) -> (usize, usize) {
        let mut rank = rank;
        let mut block = 0;
        let mut step = (self.tree.len() + 1).next_power_of_two();

        while step > 0 {
            if let Some(&ones) = self.tree.get(block + step - 1) {
                // The last node may cover an incomplete block.
                let end = ((block + step) * BLOCK_BITS).min(self.bits.len());
                let count = target.count(ones, end - block * BLOCK_BITS);

                if count <= rank {
                    rank -= count;
                    block += step;
                }
            }

            step /= 2;
        }

        (block, rank)
    }
}
