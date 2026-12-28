//! Iterators over bit positions and bit values.

use core::iter::FusedIterator;

use crate::expr::Not;
use crate::ops::BitOps;
use crate::source::BitSource;
use crate::word::{WORD_BITS, Word, word_mask, words_for};

/// Iterator over the positions of set bits, in ascending order.
///
/// Created by [`BitOps::iter_ones`]. The current word is cached, so each step costs a
/// trailing-zero count and one bit clear.
///
/// The ones are counted when the iterator is created, and the count is updated once per
/// word, so [`len`](ExactSizeIterator::len) takes constant time. Use [`BitOps::first_one`]
/// to find a single position without that count.
///
/// A [`BitViewCell`](crate::BitViewCell) can change during the iteration. The iterator then
/// stays in range, but it can miss changed bits, and its length is no longer exact.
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
    /// Number of ones in the words strictly between front and back.
    between: usize,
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
        let between = if back_index <= 1 {
            0
        } else {
            source.count_ones() - ones_in(front) - ones_in(back)
        };

        Self {
            source,
            front_index: 0,
            front,
            back_index,
            back,
            between,
        }
    }

    /// Loads the next word that has a one into the empty front; false if there is none.
    #[inline]
    fn refill_front(&mut self) -> bool {
        if self.between == 0 {
            return self.take_back();
        }

        while self.front == 0 {
            self.front_index += 1;

            // Only reached if the bits changed after they were counted.
            if self.front_index >= self.back_index {
                return self.take_back();
            }

            self.front = self.source.word(self.front_index);
        }

        self.between = self.between.saturating_sub(ones_in(self.front));

        true
    }

    /// Moves the back word to the empty front; false if it has no ones.
    #[inline]
    fn take_back(&mut self) -> bool {
        self.between = 0;
        self.front_index = self.back_index;
        self.front = core::mem::take(&mut self.back);

        self.front != 0
    }

    /// Loads the previous word that has a one into the empty back; false if there is none.
    ///
    /// The bits of the front word stay in front.
    #[inline]
    fn refill_back(&mut self) -> bool {
        if self.between == 0 {
            return false;
        }

        while self.back == 0 {
            // Only true if the bits changed after they were counted.
            if self.back_index <= self.front_index + 1 {
                self.between = 0;

                return false;
            }

            self.back_index -= 1;
            self.back = self.source.word(self.back_index);
        }

        self.between = self.between.saturating_sub(ones_in(self.back));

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
        let len = self.between + ones_in(self.front) + ones_in(self.back);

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
