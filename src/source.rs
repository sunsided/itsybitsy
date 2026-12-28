//! The traits that connect storage, views and expressions to the kernels.

use crate::word::{BLOCK_WORDS, Block, Word};

/// A finite sequence of bits that can be read one [`Word`] at a time.
///
/// Containers, views and lazy expressions all implement this trait, so every operation in
/// [`BitOps`](crate::BitOps) works on each of them and on any combination.
///
/// Implementing it for your own type takes a length and a word accessor:
///
/// ```
/// use itsybitsy::{BitSource, Word, prelude::*};
///
/// /// Every third bit is set, without any storage.
/// struct EveryThird(usize);
///
/// impl BitSource for EveryThird {
///     fn bit_len(&self) -> usize {
///         self.0
///     }
///
///     fn word(&self, index: usize) -> Word {
///         let bits = itsybitsy::WORD_BITS;
///         (0..bits)
///             .filter(|bit| (index * bits + bit) % 3 == 0)
///             .fold(0, |word, bit| word | 1 << bit)
///     }
/// }
///
/// assert_eq!(EveryThird(100).count_ones(), 34);
/// ```
pub trait BitSource {
    /// Number of bits in the sequence.
    fn bit_len(&self) -> usize;

    /// Returns bits `index * WORD_BITS ..`, least significant bit first.
    ///
    /// Callers only pass `index < words_for(self.bit_len())`; other values may panic. Bits
    /// past the end of the sequence may have any value: consumers mask the last word.
    fn word(&self, index: usize) -> Word;

    /// Returns the 512 bits starting at `index * BLOCK_BITS`.
    ///
    /// Callers only pass blocks that lie completely inside the sequence. Override this when
    /// a block can be fetched faster than word by word.
    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn block(&self, index: usize) -> Block {
        core::array::from_fn(|offset| self.word(index * BLOCK_WORDS + offset))
    }
}

impl<S: BitSource + ?Sized> BitSource for &S {
    #[inline]
    fn bit_len(&self) -> usize {
        (**self).bit_len()
    }

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn word(&self, index: usize) -> Word {
        (**self).word(index)
    }

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn block(&self, index: usize) -> Block {
        (**self).block(index)
    }
}

/// A bit sequence that can be overwritten in place.
///
/// [`BitOpsMut`](crate::BitOpsMut) builds assignment, state transitions and compound
/// operators on top of it.
pub trait BitSink: BitSource {
    /// Replaces the bits of word `index` that are set in `mask` with those of `value`.
    ///
    /// `mask` never selects bits past the end of the sequence.
    fn set_word(&mut self, index: usize, value: Word, mask: Word);

    /// Returns the backing words when the sequence is stored exactly as [`BitSource::word`]
    /// presents it, which enables the fast bulk path.
    ///
    /// Callers keep the unused bits of the last word zero.
    #[inline]
    fn as_words_mut(&mut self) -> Option<&mut [Word]> {
        None
    }
}

/// Reads block `index` from plain word storage.
#[expect(
    clippy::inline_always,
    reason = "must inherit the caller's target features"
)]
#[inline(always)]
pub(crate) fn block_of(words: &[Word], index: usize) -> Block {
    let start = index * BLOCK_WORDS;
    let mut block = [0; BLOCK_WORDS];
    block.copy_from_slice(&words[start..start + BLOCK_WORDS]);

    block
}
