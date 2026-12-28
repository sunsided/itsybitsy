//! Iterators over bit positions and bit values.

use core::iter::FusedIterator;

use crate::expr::Not;
use crate::kernel;
use crate::ops::BitOps;
use crate::source::BitSource;
use crate::word::{WORD_BITS, Word, word_mask, words_for};

/// Iterator over the positions of set bits, in ascending order.
///
/// Created by [`BitOps::iter_ones`]. The current word is cached, so each step costs a
/// trailing-zero count and one bit clear.
///
/// Nothing is counted in advance. [`size_hint`](Iterator::size_hint) and
/// [`len`](ExactSizeIterator::len) are exact, but each call counts the ones that are left,
/// in time linear in the number of words. `collect` does this once to allocate the right size.
///
/// A [`BitViewCell`](crate::BitViewCell) can change during the iteration. The iterator then
/// stays in range, but it can miss changed bits.
#[derive(Clone, Debug)]
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct Ones<S> {
    /// The sequence to search.
    source: S,
    /// Index of the word cached in `front`.
    front_index: usize,
    /// Bits of the front word that were not yielded yet.
    front: Word,
    /// Index of the word cached in `back`, greater than `front_index` while `back` has bits.
    back_index: usize,
    /// Bits of the back word that were not yielded yet.
    back: Word,
}

/// Iterator over the positions of cleared bits, in ascending order.
///
/// Created by [`BitOps::iter_zeros`].
pub type Zeros<S> = Ones<Not<S>>;

impl<S: BitSource> Ones<S> {
    /// Starts an iteration over all set bits of `source`.
    #[inline]
    pub(crate) fn new(source: S) -> Self {
        let bits = source.bit_len();
        let back_index = words_for(bits).saturating_sub(1);
        let load = |index| source.word(index) & word_mask(bits, index);
        let front = if bits == 0 { 0 } else { load(0) };
        let back = if back_index == 0 { 0 } else { load(back_index) };

        Self {
            source,
            front_index: 0,
            front,
            back_index,
            back,
        }
    }

    /// Loads the next word that has a one into the empty front; false if there is none.
    #[inline]
    fn refill_front(&mut self) -> bool {
        while self.front == 0 {
            if self.front_index + 1 >= self.back_index {
                self.front_index = self.back_index;
                self.front = core::mem::take(&mut self.back);

                return self.front != 0;
            }

            self.front_index += 1;
            self.front = self.source.word(self.front_index);
        }

        true
    }

    /// Loads the previous word that has a one into the empty back; false if there is none.
    ///
    /// The bits of the front word stay in front.
    #[inline]
    fn refill_back(&mut self) -> bool {
        while self.back == 0 {
            if self.front_index + 1 >= self.back_index {
                return false;
            }

            self.back_index -= 1;
            self.back = self.source.word(self.back_index);
        }

        true
    }
}

/// Counts the ones in `word`.
#[inline]
fn ones_in(word: Word) -> usize {
    word.count_ones() as usize
}

/// Returns the position of the lowest set bit of `word` and clears it.
#[inline]
fn take_lowest(word: &mut Word) -> usize {
    let bit = word.trailing_zeros() as usize;
    *word &= *word - 1;

    bit
}

/// Returns the position of the highest set bit of `word` and clears it.
#[inline]
fn take_highest(word: &mut Word) -> usize {
    let bit = WORD_BITS - 1 - word.leading_zeros() as usize;
    *word &= !(1 << bit);

    bit
}

impl<S: BitSource> Iterator for Ones<S> {
    type Item = usize;

    #[inline]
    fn next(&mut self) -> Option<usize> {
        if self.front == 0 && !self.refill_front() {
            return None;
        }

        Some(self.front_index * WORD_BITS + take_lowest(&mut self.front))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let between = kernel::count_words(&self.source, self.front_index + 1..self.back_index);
        let len = between + ones_in(self.front) + ones_in(self.back);

        (len, Some(len))
    }

    #[inline]
    fn count(self) -> usize {
        self.len()
    }

    #[inline]
    fn last(mut self) -> Option<usize> {
        self.next_back()
    }

    #[inline]
    fn fold<B, F: FnMut(B, usize) -> B>(mut self, init: B, mut f: F) -> B {
        let mut result = init;

        while self.front != 0 || self.refill_front() {
            let base = self.front_index * WORD_BITS;

            while self.front != 0 {
                result = f(result, base + take_lowest(&mut self.front));
            }
        }

        result
    }
}

impl<S: BitSource> DoubleEndedIterator for Ones<S> {
    #[inline]
    fn next_back(&mut self) -> Option<usize> {
        if self.back != 0 || self.refill_back() {
            return Some(self.back_index * WORD_BITS + take_highest(&mut self.back));
        }

        if self.front == 0 {
            return None;
        }

        Some(self.front_index * WORD_BITS + take_highest(&mut self.front))
    }
}

impl<S: BitSource> ExactSizeIterator for Ones<S> {}

impl<S: BitSource> FusedIterator for Ones<S> {}

/// Iterator over all bit values, from the first to the last.
///
/// Created by [`BitOps::iter_bits`].
#[derive(Clone, Debug)]
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct Bits<S> {
    /// The sequence to read.
    source: S,
    /// Position of the next bit from the front.
    start: usize,
    /// Position after the next bit from the back.
    end: usize,
}

impl<S: BitSource> Bits<S> {
    /// Starts an iteration over all bits of `source`.
    #[inline]
    pub(crate) fn new(source: S) -> Self {
        Self {
            start: 0,
            end: source.bit_len(),
            source,
        }
    }
}

impl<S: BitSource> Iterator for Bits<S> {
    type Item = bool;

    #[inline]
    fn next(&mut self) -> Option<bool> {
        if self.start == self.end {
            return None;
        }

        let bit = self.source.bit(self.start);
        self.start += 1;

        Some(bit)
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.end - self.start;

        (len, Some(len))
    }

    #[inline]
    fn nth(&mut self, n: usize) -> Option<bool> {
        self.start += n.min(self.end - self.start);

        self.next()
    }
}

impl<S: BitSource> DoubleEndedIterator for Bits<S> {
    #[inline]
    fn next_back(&mut self) -> Option<bool> {
        if self.start == self.end {
            return None;
        }

        self.end -= 1;

        Some(self.source.bit(self.end))
    }
}

impl<S: BitSource> ExactSizeIterator for Bits<S> {}

impl<S: BitSource> FusedIterator for Bits<S> {}
