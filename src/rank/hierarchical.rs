//! Absolute counts per superblock and relative counts per block.

use alloc::vec::Vec;

use super::{Target, check_position, last_at_most, position_in_word, rank_in_word};
use crate::source::BitSource;
use crate::word::{BLOCK_BITS, BLOCK_WORDS, WORD_BITS, word_mask, words_for};

/// Number of blocks in a superblock.
///
/// A superblock has 2^16 bits. The count before its last block is at most 2^16 - 512, so
/// relative counts fit in a `u16`.
const SUPER_BLOCKS: usize = 128;

/// Rank and select index with a small memory overhead.
///
/// Stores one absolute count for every 65536 bits and one 16-bit count for every 512 bits.
/// Rank reads two counts and at most one block of the bits.
#[derive(Clone, Debug)]
pub struct RankSelect<B> {
    /// The indexed bits.
    bits: B,
    /// Entry `i` counts the ones before superblock `i`.
    supers: Vec<usize>,
    /// Entry `i` counts the ones between the start of its superblock and block `i`.
    blocks: Vec<u16>,
    /// Number of ones in all bits.
    ones: usize,
}

impl<B: BitSource> RankSelect<B> {
    /// Indexes `bits` in one pass.
    #[must_use]
    pub fn new(bits: B) -> Self {
        let len = bits.bit_len();
        let words = words_for(len);
        // One more entry than complete blocks, so that `len` is a valid position.
        let block_count = len / BLOCK_BITS + 1;
        let mut supers = Vec::with_capacity(block_count.div_ceil(SUPER_BLOCKS));
        let mut blocks = Vec::with_capacity(block_count);
        let mut ones = 0;
        let mut relative = 0_u16;

        for block in 0..block_count {
            if block.is_multiple_of(SUPER_BLOCKS) {
                supers.push(ones);
                relative = 0;
            }

            blocks.push(relative);
            let first = block * BLOCK_WORDS;
            let mut count = 0_u16;

            for index in first..words.min(first + BLOCK_WORDS) {
                let word = bits.word(index) & word_mask(len, index);
                count += u16::from(word.count_ones().to_le_bytes()[0]);
            }

            // Wraps only after the last block of a superblock, where it is reset.
            relative = relative.wrapping_add(count);
            ones += usize::from(count);
        }

        Self {
            bits,
            supers,
            blocks,
            ones,
        }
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
        self.ones
    }

    /// Counts the ones before `block`.
    #[inline]
    fn before_block(&self, block: usize) -> usize {
        self.supers[block / SUPER_BLOCKS] + usize::from(self.blocks[block])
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
        let block = position / BLOCK_BITS;
        let mut rank = self.before_block(block);

        for index in block * BLOCK_WORDS..position / WORD_BITS {
            rank += self.bits.word(index).count_ones() as usize;
        }

        rank + rank_in_word(&self.bits, position)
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

    /// Finds the one that has `rank` ones before it.
    ///
    /// Two binary searches over the counts, then at most one block of the bits.
    #[must_use]
    #[inline]
    pub fn select1(&self, rank: usize) -> Option<usize> {
        self.select(Target(true), rank)
    }

    /// Finds the zero that has `rank` zeros before it.
    ///
    /// Two binary searches over the counts, then at most one block of the bits.
    #[must_use]
    #[inline]
    pub fn select0(&self, rank: usize) -> Option<usize> {
        self.select(Target(false), rank)
    }

    /// Finds the target bit that has `rank` target bits before it.
    fn select(&self, target: Target, rank: usize) -> Option<usize> {
        if rank >= target.count(self.ones, self.bits.bit_len()) {
            return None;
        }

        let block = self.select_block(target, rank);
        let mut rank = rank - target.count(self.before_block(block), block * BLOCK_BITS);
        let mut index = block * BLOCK_WORDS;

        loop {
            let count = target.word(&self.bits, index).count_ones() as usize;

            if rank < count {
                return Some(position_in_word(&self.bits, index, target, rank));
            }

            rank -= count;
            index += 1;
        }
    }

    /// Finds the last block that has at most `rank` target bits before it.
    fn select_block(&self, target: Target, rank: usize) -> usize {
        let super_bits = SUPER_BLOCKS * BLOCK_BITS;
        let superblock = last_at_most(self.supers.len(), rank, |index| {
            target.count(self.supers[index], index * super_bits)
        });
        let first = superblock * SUPER_BLOCKS;
        let candidates = (self.blocks.len() - first).min(SUPER_BLOCKS);

        first
            + last_at_most(candidates, rank, |index| {
                let block = first + index;
                target.count(self.before_block(block), block * BLOCK_BITS)
            })
    }
}
