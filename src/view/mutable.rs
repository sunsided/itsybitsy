//! Writing through views.

use core::ops::RangeBounds;

use super::{BitView, BitViewMut, MemoryMut, View, resolve_range};
use crate::effects::BitOpsMut;
use crate::order::BitOrder;
use crate::source::BitSource;
use crate::store::BitStore;
use crate::word::{WORD_BITS, Word, check_index, low_mask};

/// Reverses the lowest `count` bits of `word`, whose other bits are zero.
#[inline]
fn reverse_low(word: Word, count: usize) -> Word {
    if count == 0 {
        0
    } else {
        word.reverse_bits() >> (WORD_BITS - count)
    }
}

impl<M: MemoryMut, O: BitOrder> View<M, O> {
    /// Replaces the bits selected by `mask` in the word-sized run that starts at `position`.
    #[inline]
    pub(super) fn store_word(&mut self, position: usize, value: Word, mask: Word) {
        let bits = M::Element::BITS;
        let position = self.start + position;
        let mut index = position / bits;
        let offset = position % bits;
        let value = value.to_u64();
        let mask = mask.to_u64();
        self.merge(index, value << offset, mask << offset);
        let mut done = bits - offset;

        while done < WORD_BITS && mask >> done != 0 {
            index += 1;
            self.merge(index, value >> done, mask >> done);
            done += bits;
        }
    }

    /// Replaces the bits selected by `mask` in one element; both are in `Lsb0` order.
    #[inline]
    fn merge(&mut self, index: usize, value: u64, mask: u64) {
        let old = O::arrange(self.memory.read(index)).to_u64();
        let new = M::Element::from_u64((old & !mask) | (value & mask));

        self.memory.write(index, O::arrange(new));
    }

    /// Overwrites `count` bits starting at `position`; `count` is at most [`WORD_BITS`].
    #[inline]
    fn store_bits(&mut self, position: usize, count: usize, value: Word) {
        if count > 0 {
            self.store_word(position, value, low_mask(count));
        }
    }

    /// Writes the bit at `index`. Constant time.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    #[inline]
    #[track_caller]
    pub fn set(&mut self, index: usize, value: bool) {
        check_index(index, self.len);

        self.store_word(index, Word::from(value), 1);
    }

    /// Inverts the bit at `index` and returns its new value. Constant time.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    #[inline]
    #[track_caller]
    pub fn toggle(&mut self, index: usize) -> bool {
        check_index(index, self.len);
        let value = self.load_bits(index, 1) == 0;
        self.store_word(index, Word::from(value), 1);

        value
    }

    /// Exchanges two bits. Constant time.
    ///
    /// # Panics
    ///
    /// Panics if an index is out of range.
    #[inline]
    #[track_caller]
    pub fn swap(&mut self, first: usize, second: usize) {
        check_index(first, self.len);
        check_index(second, self.len);
        let value = self.load_bits(first, 1);
        self.store_word(first, self.load_bits(second, 1), 1);
        self.store_word(second, value, 1);
    }

    /// Overwrites all bits with those of `source`, once.
    ///
    /// The same as [`BitOpsMut::assign`]. If `source` is a [`BitViewCell`](super::BitViewCell)
    /// that overlaps this view, bits can be overwritten before they are read. Use
    /// [`copy_within`](Self::copy_within) on a view of both ranges instead.
    ///
    /// # Panics
    ///
    /// Panics if the lengths differ.
    #[inline]
    #[track_caller]
    pub fn copy_from<S: BitSource>(&mut self, source: S) {
        self.assign(source);
    }

    /// Copies the bits in `range` to the run that starts at `target`. The runs may overlap.
    ///
    /// # Panics
    ///
    /// Panics if either run is out of range.
    #[track_caller]
    pub fn copy_within<R: RangeBounds<usize>>(&mut self, range: R, target: usize) {
        let range = resolve_range(&range, self.len);
        let count = range.len();
        assert!(target <= self.len - count, "bit range out of range");

        if target <= range.start {
            self.move_down(range.start, target, count);
        } else {
            self.move_up(range.start, target, count);
        }
    }

    /// Copies `count` bits to a lower position, first word first.
    fn move_down(&mut self, source: usize, target: usize, count: usize) {
        for offset in (0..count).step_by(WORD_BITS) {
            let width = (count - offset).min(WORD_BITS);
            let word = self.load_bits(source + offset, width);
            self.store_bits(target + offset, width, word);
        }
    }

    /// Copies `count` bits to a higher position, last word first.
    fn move_up(&mut self, source: usize, target: usize, count: usize) {
        let mut rest = count;

        while rest > 0 {
            let width = rest.min(WORD_BITS);
            rest -= width;
            let word = self.load_bits(source + rest, width);
            self.store_bits(target + rest, width, word);
        }
    }

    /// Reverses the order of all bits, a word at a time.
    pub fn reverse(&mut self) {
        self.reverse_range(0, self.len);
    }

    /// Reverses the bits `start..end`.
    fn reverse_range(&mut self, start: usize, end: usize) {
        let mut start = start;
        let mut end = end;

        while end - start >= 2 * WORD_BITS {
            end -= WORD_BITS;
            let front = self.load_word(start).reverse_bits();
            let back = self.load_word(end).reverse_bits();
            self.store_word(start, back, Word::MAX);
            self.store_word(end, front, Word::MAX);
            start += WORD_BITS;
        }

        let front_len = (end - start) / 2;
        let back_len = end - start - front_len;
        let front = self.load_bits(start, front_len);
        let back = self.load_bits(start + front_len, back_len);
        self.store_bits(start, back_len, reverse_low(back, back_len));
        self.store_bits(start + back_len, front_len, reverse_low(front, front_len));
    }

    /// Moves every bit `count` positions towards the start; the first ones wrap to the end.
    ///
    /// Makes two passes and needs no memory.
    ///
    /// # Panics
    ///
    /// Panics if `count` is greater than the length.
    #[track_caller]
    pub fn rotate_left(&mut self, count: usize) {
        assert!(count <= self.len, "bit index out of range");

        self.reverse_range(0, count);
        self.reverse_range(count, self.len);
        self.reverse();
    }

    /// Moves every bit `count` positions towards the end; the last ones wrap to the start.
    ///
    /// Makes two passes and needs no memory.
    ///
    /// # Panics
    ///
    /// Panics if `count` is greater than the length.
    #[track_caller]
    pub fn rotate_right(&mut self, count: usize) {
        assert!(count <= self.len, "bit index out of range");

        self.rotate_left(self.len - count);
    }

    /// Moves every bit `count` positions towards the start and clears the end.
    ///
    /// Shifting by the length or more clears everything.
    pub fn shift_left(&mut self, count: usize) {
        let kept = self.len.saturating_sub(count);
        self.move_down(self.len - kept, 0, kept);
        self.clear_range(kept, self.len);
    }

    /// Moves every bit `count` positions towards the end and clears the start.
    ///
    /// Shifting by the length or more clears everything.
    pub fn shift_right(&mut self, count: usize) {
        let kept = self.len.saturating_sub(count);
        self.move_up(0, self.len - kept, kept);
        self.clear_range(0, self.len - kept);
    }

    /// Clears the bits `start..end`.
    fn clear_range(&mut self, start: usize, end: usize) {
        for position in (start..end).step_by(WORD_BITS) {
            self.store_bits(position, (end - position).min(WORD_BITS), 0);
        }
    }
}

impl<T: BitStore, O: BitOrder> BitViewMut<'_, T, O> {
    /// Borrows the bits as a shared view.
    #[must_use]
    #[inline]
    pub fn as_view(&self) -> BitView<'_, T, O> {
        View {
            memory: self.memory,
            start: self.start,
            len: self.len,
            order: self.order,
        }
    }

    /// Borrows the bits in `range` as an exclusive view. Constant time.
    ///
    /// # Panics
    ///
    /// Panics if the range is reversed or out of range.
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn slice_mut<R: RangeBounds<usize>>(&mut self, range: R) -> BitViewMut<'_, T, O> {
        View {
            memory: &mut *self.memory,
            start: self.start,
            len: self.len,
            order: self.order,
        }
        .slice(range)
    }

    /// Splits the view in two at bit `position`. Constant time.
    ///
    /// Both halves write complete elements, so they must not share one. Convert the view
    /// with [`into_cell`](Self::into_cell) to split inside an element.
    ///
    /// # Panics
    ///
    /// Panics if `position` is greater than the length, or if it falls inside an element
    /// and both halves have bits in that element.
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn split_at_mut(self, position: usize) -> (Self, Self) {
        assert!(position <= self.len, "bit index out of range");
        let boundary = self.start + position;
        let shared = !boundary.is_multiple_of(T::BITS) && position != 0 && position != self.len;
        assert!(!shared, "exclusive views split at element boundaries only");

        // At either end one half is empty, so it can give up the shared element.
        let elements = if position == 0 {
            0
        } else {
            boundary.div_ceil(T::BITS)
        };
        let (left, right) = self.memory.split_at_mut(elements);
        let left_start = if position == 0 { 0 } else { self.start };
        let right_start = if position == 0 { self.start } else { 0 };

        (
            Self {
                memory: left,
                start: left_start,
                len: position,
                order: self.order,
            },
            Self {
                memory: right,
                start: right_start,
                len: self.len - position,
                order: self.order,
            },
        )
    }
}
