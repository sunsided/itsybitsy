//! Splitting, comparing and searching.

use core::iter::FusedIterator;

use super::{Memory, View};
use crate::ops::BitOps;
use crate::order::BitOrder;
use crate::source::BitSource;
use crate::word::{WORD_BITS, low_mask};

impl<M: Memory + Copy, O: BitOrder> View<M, O> {
    /// Splits the view in two at bit `position`. Constant time.
    ///
    /// # Panics
    ///
    /// Panics if `position` is greater than the length.
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn split_at(self, position: usize) -> (Self, Self) {
        (self.slice(..position), self.slice(position..))
    }

    /// Iterates over adjacent pieces of `size` bits; the last one may be shorter.
    ///
    /// # Panics
    ///
    /// Panics if `size` is zero.
    #[inline]
    #[track_caller]
    pub fn chunks(self, size: usize) -> Chunks<M, O> {
        assert!(size > 0, "the chunk size must not be zero");

        Chunks { rest: self, size }
    }

    /// Iterates over all overlapping runs of `size` bits.
    ///
    /// # Panics
    ///
    /// Panics if `size` is zero.
    #[inline]
    #[track_caller]
    pub fn windows(self, size: usize) -> Windows<M, O> {
        assert!(size > 0, "the window size must not be zero");

        Windows { rest: self, size }
    }

    /// Tests whether the view begins with `needle`. An empty needle always matches.
    #[must_use]
    #[inline]
    pub fn starts_with<S: BitSource>(self, needle: S) -> bool {
        let len = needle.bit_len();

        len <= self.len && self.slice(..len).bits_eq(needle)
    }

    /// Tests whether the view ends with `needle`. An empty needle always matches.
    #[must_use]
    #[inline]
    pub fn ends_with<S: BitSource>(self, needle: S) -> bool {
        let len = needle.bit_len();

        len <= self.len && self.slice(self.len - len..).bits_eq(needle)
    }

    /// Tests whether `needle` occurs anywhere. An empty needle always does.
    ///
    /// See [`find`](Self::find) for the cost.
    #[must_use]
    #[inline]
    pub fn contains<S: BitSource>(self, needle: S) -> bool {
        self.find(needle).is_some()
    }

    /// Returns the first position where `needle` occurs. An empty needle occurs at 0.
    ///
    /// Compares one word per position and the rest only on a match, so the usual cost is
    /// linear in the length. Repetitive data can raise it to the product of both lengths.
    #[must_use]
    pub fn find<S: BitSource>(self, needle: S) -> Option<usize> {
        let len = needle.bit_len();

        if len == 0 {
            return Some(0);
        }

        let first_len = len.min(WORD_BITS);
        let first = needle.word(0) & low_mask(first_len);
        let positions = 0..=self.len.checked_sub(len)?;

        positions.into_iter().find(|&position| {
            self.load_bits(position, first_len) == first
                && (len <= WORD_BITS || self.slice(position..position + len).bits_eq(&needle))
        })
    }
}

/// Iterator over adjacent pieces of a view. Created by [`View::chunks`].
#[derive(Clone, Debug)]
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct Chunks<M: Memory, O: BitOrder> {
    /// The part not yielded yet.
    rest: View<M, O>,
    /// Number of bits per piece, never zero.
    size: usize,
}

impl<M: Memory + Copy, O: BitOrder> Iterator for Chunks<M, O> {
    type Item = View<M, O>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.rest.is_empty() {
            return None;
        }

        let (chunk, rest) = self.rest.split_at(self.size.min(self.rest.len));
        self.rest = rest;

        Some(chunk)
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.rest.len.div_ceil(self.size);

        (len, Some(len))
    }
}

impl<M: Memory + Copy, O: BitOrder> DoubleEndedIterator for Chunks<M, O> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        let last = self.len().checked_sub(1)?;
        let (rest, chunk) = self.rest.split_at(last * self.size);
        self.rest = rest;

        Some(chunk)
    }
}

impl<M: Memory + Copy, O: BitOrder> ExactSizeIterator for Chunks<M, O> {}

impl<M: Memory + Copy, O: BitOrder> FusedIterator for Chunks<M, O> {}

/// Iterator over overlapping runs of a view. Created by [`View::windows`].
#[derive(Clone, Debug)]
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct Windows<M: Memory, O: BitOrder> {
    /// The part that later windows lie in.
    rest: View<M, O>,
    /// Number of bits per window, never zero.
    size: usize,
}

impl<M: Memory + Copy, O: BitOrder> Iterator for Windows<M, O> {
    type Item = View<M, O>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.size > self.rest.len {
            return None;
        }

        let window = self.rest.slice(..self.size);
        self.rest = self.rest.slice(1..);

        Some(window)
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = (self.rest.len + 1).saturating_sub(self.size);

        (len, Some(len))
    }
}

impl<M: Memory + Copy, O: BitOrder> DoubleEndedIterator for Windows<M, O> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.size > self.rest.len {
            return None;
        }

        let end = self.rest.len;
        let window = self.rest.slice(end - self.size..);
        self.rest = self.rest.slice(..end - 1);

        Some(window)
    }
}

impl<M: Memory + Copy, O: BitOrder> ExactSizeIterator for Windows<M, O> {}

impl<M: Memory + Copy, O: BitOrder> FusedIterator for Windows<M, O> {}
