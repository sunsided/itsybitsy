//! Bulk evaluation of [`BitSource`]s.
//!
//! Each kernel walks whole 512-bit blocks first and finishes word by word. The kernels are
//! generic over the source and always inlined, so [`dispatch`] can compile the same loop for
//! several instruction sets and an entire expression ends up in one vectorized loop.
//!
//! ```mermaid
//! flowchart LR
//!     S[BitSource] --> K[Kernel::run]
//!     K --> D{length and CPU}
//!     D --> B[target baseline]
//!     D --> A[AVX2]
//!     D --> X[AVX-512]
//! ```

mod dispatch;

use core::ops::Range;

use crate::source::{BitSink, BitSource};
use crate::word::{
    BLOCK_BITS, BLOCK_WORDS, Block, WORD_BITS, Word, check_lengths, clear_tail, tail_mask,
    word_mask, words_for,
};

/// A loop that can be compiled for different instruction sets.
trait Kernel {
    /// What the loop computes.
    type Output;

    /// Runs the loop. Implementations are `#[inline]` so that they inherit the
    /// instruction set of the caller.
    fn run(self) -> Self::Output;
}

/// Counts the ones of a source.
#[derive(Clone)]
struct CountOnes<S>(S);

impl<S: BitSource> Kernel for CountOnes<S> {
    type Output = usize;

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn run(self) -> usize {
        let words = self.0.bit_len() / WORD_BITS;

        count_range(&self.0, 0..words) + tail_word(&self.0).count_ones() as usize
    }
}

/// Counts the ones in some words of a source.
struct CountWords<S> {
    /// The source.
    source: S,
    /// Indexes of the words, without an incomplete last word.
    words: Range<usize>,
}

impl<S: BitSource> Kernel for CountWords<S> {
    type Output = usize;

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn run(self) -> usize {
        count_range(&self.source, self.words)
    }
}

/// Counts the ones in complete words, in whole blocks where possible.
#[expect(
    clippy::inline_always,
    reason = "must inherit the caller's target features"
)]
#[inline(always)]
fn count_range<S: BitSource>(source: &S, words: Range<usize>) -> usize {
    let first_block = words.start.div_ceil(BLOCK_WORDS);
    let last_block = (words.end / BLOCK_WORDS).max(first_block);
    let mut count = 0;

    for index in words.start..words.end.min(first_block * BLOCK_WORDS) {
        count += source.word(index).count_ones() as usize;
    }

    for index in first_block..last_block {
        count += count_block(&source.block(index));
    }

    for index in last_block * BLOCK_WORDS..words.end {
        count += source.word(index).count_ones() as usize;
    }

    count
}

/// Returns the incomplete last word of `source` without its unused bits, or zero.
#[expect(
    clippy::inline_always,
    reason = "must inherit the caller's target features"
)]
#[inline(always)]
fn tail_word<S: BitSource>(source: &S) -> Word {
    let bits = source.bit_len();

    if bits.is_multiple_of(WORD_BITS) {
        0
    } else {
        source.word(bits / WORD_BITS) & tail_mask(bits)
    }
}

/// Counts the ones in one block.
#[expect(
    clippy::inline_always,
    reason = "must inherit the caller's target features"
)]
#[inline(always)]
fn count_block(block: &Block) -> usize {
    let mut count = 0;

    for word in block {
        count += word.count_ones() as usize;
    }

    count
}

/// Tests whether a source has a one, stopping at the first block that does.
#[derive(Clone)]
struct AnyOne<S>(S);

impl<S: BitSource> Kernel for AnyOne<S> {
    type Output = bool;

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn run(self) -> bool {
        let bits = self.0.bit_len();
        let blocks = bits / BLOCK_BITS;

        for index in 0..blocks {
            if self.0.block(index).iter().fold(0, |all, word| all | word) != 0 {
                return true;
            }
        }

        (blocks * BLOCK_WORDS..bits / WORD_BITS).any(|index| self.0.word(index) != 0)
            || tail_word(&self.0) != 0
    }
}

/// Computes new words from old ones; the write side of a kernel.
pub(crate) trait Transform {
    /// Returns the new value of word `index`.
    fn word(&self, index: usize, old: Word) -> Word;

    /// Returns the new value of block `index`.
    fn block(&self, index: usize, old: Block) -> Block;
}

/// Combines the old words with a source through a bitwise function.
pub(crate) struct Combine<S, F>(pub(crate) S, pub(crate) F);

impl<S: BitSource, F: Fn(Word, Word) -> Word> Transform for Combine<S, F> {
    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn word(&self, index: usize, old: Word) -> Word {
        (self.1)(old, self.0.word(index))
    }

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn block(&self, index: usize, mut old: Block) -> Block {
        let new = self.0.block(index);

        for (old, new) in old.iter_mut().zip(new) {
            *old = (self.1)(*old, new);
        }

        old
    }
}

/// Clears the bits of the second source, then sets those of the first.
pub(crate) struct Effects<A, D>(pub(crate) A, pub(crate) D);

impl<A: BitSource, D: BitSource> Transform for Effects<A, D> {
    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn word(&self, index: usize, old: Word) -> Word {
        (old & !self.1.word(index)) | self.0.word(index)
    }

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn block(&self, index: usize, mut old: Block) -> Block {
        let adds = self.0.block(index);
        let deletes = self.1.block(index);

        for ((old, add), delete) in old.iter_mut().zip(adds).zip(deletes) {
            *old = (*old & !delete) | add;
        }

        old
    }
}

/// Applies a [`Transform`] to plain word storage.
struct Update<'a, T> {
    /// The words to rewrite.
    words: &'a mut [Word],
    /// Number of bits in use in `words`.
    bits: usize,
    /// Computes the new words.
    transform: T,
}

impl<T: Transform> Kernel for Update<'_, T> {
    type Output = ();

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn run(self) {
        let blocks = self.bits / BLOCK_BITS;
        let (body, rest) = self.words.split_at_mut(blocks * BLOCK_WORDS);
        let (body, _) = body.as_chunks_mut::<BLOCK_WORDS>();

        for (index, block) in body.iter_mut().enumerate() {
            *block = self.transform.block(index, *block);
        }

        for (offset, word) in rest.iter_mut().enumerate() {
            *word = self.transform.word(blocks * BLOCK_WORDS + offset, *word);
        }

        clear_tail(rest, self.bits);
    }
}

/// Applies a [`Transform`] to plain word storage and records which bits changed.
struct UpdateDelta<'a, T> {
    /// The words to rewrite.
    words: &'a mut [Word],
    /// Receives the changed bits; same length as `words`.
    changes: &'a mut [Word],
    /// Number of bits in use in `words`.
    bits: usize,
    /// Computes the new words.
    transform: T,
}

impl<T: Transform> Kernel for UpdateDelta<'_, T> {
    type Output = ();

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn run(self) {
        let blocks = self.bits / BLOCK_BITS;
        let (body, rest) = self.words.split_at_mut(blocks * BLOCK_WORDS);
        let (body, _) = body.as_chunks_mut::<BLOCK_WORDS>();
        let (body_changes, rest_changes) = self.changes.split_at_mut(blocks * BLOCK_WORDS);
        let (body_changes, _) = body_changes.as_chunks_mut::<BLOCK_WORDS>();

        for (index, (block, change)) in body.iter_mut().zip(body_changes).enumerate() {
            let new = self.transform.block(index, *block);

            for ((change, old), new) in change.iter_mut().zip(*block).zip(new) {
                *change = old ^ new;
            }

            *block = new;
        }

        for (offset, (word, change)) in rest.iter_mut().zip(rest_changes).enumerate() {
            let index = blocks * BLOCK_WORDS + offset;
            let new = self.transform.word(index, *word) & word_mask(self.bits, index);
            *change = *word ^ new;
            *word = new;
        }
    }
}

/// Counts the ones of `source`.
#[inline]
pub(crate) fn count_ones<S: BitSource>(source: S) -> usize {
    let bits = source.bit_len();

    dispatch::run(bits, CountOnes(source))
}

/// Counts the ones in the given words of `source`, which must not include an incomplete one.
#[inline]
pub(crate) fn count_words<S: BitSource>(source: S, words: Range<usize>) -> usize {
    dispatch::run(words.len() * WORD_BITS, CountWords { source, words })
}

/// Tests whether `source` contains a one.
#[inline]
pub(crate) fn any<S: BitSource>(source: S) -> bool {
    let bits = source.bit_len();

    dispatch::run(bits, AnyOne(source))
}

/// Applies `transform` to plain words that hold `bits` bits.
#[inline]
pub(crate) fn update_words<T: Transform>(words: &mut [Word], bits: usize, transform: T) {
    let kernel = Update {
        words,
        bits,
        transform,
    };

    dispatch::run(bits, kernel);
}

/// Applies `transform` to any sink.
#[inline]
pub(crate) fn update<K: BitSink + ?Sized, T: Transform>(sink: &mut K, transform: T) {
    let bits = sink.bit_len();

    if let Some(words) = sink.as_words_mut() {
        return update_words(words, bits, transform);
    }

    for index in 0..words_for(bits) {
        let new = transform.word(index, sink.word(index));
        sink.set_word(index, new, word_mask(bits, index));
    }
}

/// Applies `transform` to `sink` and stores the changed bits in `changes`.
///
/// Panics when the lengths differ.
#[inline]
pub(crate) fn update_delta<K, C, T>(sink: &mut K, changes: &mut C, transform: T)
where
    K: BitSink + ?Sized,
    C: BitSink + ?Sized,
    T: Transform,
{
    let bits = sink.bit_len();
    check_lengths(bits, changes.bit_len());

    if let (Some(words), Some(changes)) = (sink.as_words_mut(), changes.as_words_mut()) {
        let kernel = UpdateDelta {
            words,
            changes,
            bits,
            transform,
        };

        return dispatch::run(bits, kernel);
    }

    for index in 0..words_for(bits) {
        let mask = word_mask(bits, index);
        let old = sink.word(index);
        let new = transform.word(index, old);
        sink.set_word(index, new, mask);
        changes.set_word(index, old ^ new, mask);
    }
}
