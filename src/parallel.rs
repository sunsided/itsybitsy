//! Evaluation on several threads, with [rayon](https://docs.rs/rayon).
//!
//! Splits the work into pieces of 2^20 bits, so sequences shorter than that run on the
//! calling thread. Memory bandwidth limits the gain for simple operations: measure before
//! replacing the serial versions.

use rayon::iter::{IndexedParallelIterator, IntoParallelIterator, ParallelIterator};
use rayon::slice::ParallelSliceMut;

use crate::effects::BitOpsMut;
use crate::kernel::{self, Combine};
use crate::source::{BitSink, BitSource};
use crate::word::{BLOCK_BITS, BLOCK_WORDS, Block, WORD_BITS, Word, check_lengths};

/// Number of blocks that one task evaluates.
const TASK_BLOCKS: usize = 2048;

/// Number of bits that one task evaluates.
const TASK_BITS: usize = TASK_BLOCKS * BLOCK_BITS;

/// The part of a sequence that one task evaluates.
struct Task<'a, S: ?Sized> {
    /// The complete sequence.
    source: &'a S,
    /// First block of the part.
    first: usize,
    /// Number of bits in the part.
    len: usize,
}

impl<'a, S: BitSource + ?Sized> Task<'a, S> {
    /// Selects the part for task `index`.
    fn new(source: &'a S, index: usize) -> Self {
        Self {
            source,
            first: index * TASK_BLOCKS,
            len: (source.bit_len() - index * TASK_BITS).min(TASK_BITS),
        }
    }
}

impl<S: BitSource + ?Sized> BitSource for Task<'_, S> {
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
        self.source.word(self.first * BLOCK_WORDS + index)
    }

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn block(&self, index: usize) -> Block {
        self.source.block(self.first + index)
    }
}

/// Parallel counterparts of the bulk operations in [`BitOps`](crate::BitOps).
///
/// ```
/// use itsybitsy::{BitVec, parallel::ParBitOps};
///
/// let a = BitVec::repeat(true, 5_000_000);
/// let b = BitVec::zeros(5_000_000);
/// let mut c = BitVec::zeros(5_000_000);
/// (&a ^ &b).par_write_into(&mut c);
///
/// assert_eq!((&a & &c).par_count_ones(), 5_000_000);
/// ```
pub trait ParBitOps: BitSource + Sync {
    /// Counts the ones on several threads.
    fn par_count_ones(&self) -> usize {
        (0..self.bit_len().div_ceil(TASK_BITS))
            .into_par_iter()
            .map(|index| kernel::count_ones(Task::new(self, index)))
            .sum()
    }

    /// Evaluates the sequence into `target` on several threads.
    ///
    /// Runs on one thread if the target is a view that is not aligned to words.
    ///
    /// # Panics
    ///
    /// Panics if the lengths differ.
    #[track_caller]
    fn par_write_into<T: BitSink + ?Sized>(&self, target: &mut T) {
        check_lengths(target.bit_len(), self.bit_len());

        let Some(words) = target.as_words_mut() else {
            return target.assign(self);
        };

        words
            .par_chunks_mut(TASK_BITS / WORD_BITS)
            .enumerate()
            .for_each(|(index, words)| {
                let task = Task::new(self, index);
                kernel::update_words(words, task.len, Combine(task, |_, new| new));
            });
    }
}

impl<S: BitSource + Sync + ?Sized> ParBitOps for S {}
