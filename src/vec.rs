//! Growable bit vectors.

use alloc::vec::Vec;
use core::fmt;
use core::ops::{Index, RangeBounds};

use crate::boxed::BitBox;
use crate::expr::{Repeat, impl_assign_operators, impl_operators};
use crate::ops::BitOps;
use crate::order::Lsb0;
use crate::source::{BitSink, BitSource, block_of};
use crate::view::{BitView, BitViewMut, View, fmt_bits};
use crate::word::{Block, WORD_BITS, Word, bit_mask, check_index, clear_tail, words_for};

/// A growable sequence of bits, with the interface of a `Vec<bool>`.
///
/// Use [`BitBox`] for a set over a fixed number of integers. Queries come from [`BitOps`],
/// in-place operations from [`BitOpsMut`](crate::BitOpsMut), and searching, shifting and
/// packed integers from the views returned by [`slice`](Self::slice) and
/// [`slice_mut`](Self::slice_mut).
///
/// ```
/// use itsybitsy::{bitvec, prelude::*};
///
/// let mut bits = bitvec![1, 0, 1];
/// bits.push(true);
/// bits.insert(1, true);
///
/// assert_eq!(bits, bitvec![1, 1, 0, 1, 1]);
/// assert_eq!(bits.count_ones(), 4);
/// assert_eq!(bits.slice(1..4).load_le::<u8>(), 0b101);
/// ```
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct BitVec {
    /// Exactly `words_for(len)` words. Bits from `len` on are always zero.
    words: Vec<Word>,
    /// Number of bits in use.
    len: usize,
}

/// Builds a [`BitVec`] from bits, or from one bit and a length.
///
/// ```
/// use itsybitsy::{bitvec, prelude::*};
///
/// assert_eq!(bitvec![1, 0, 1].count_ones(), 2);
/// assert_eq!(bitvec![1; 100].count_ones(), 100);
/// assert!(bitvec![].none());
/// ```
#[macro_export]
macro_rules! bitvec {
    ($bit:expr; $len:expr) => {
        $crate::BitVec::repeat($bit != 0, $len)
    };
    ($($bit:expr),* $(,)?) => {
        <$crate::BitVec as ::core::iter::FromIterator<bool>>::from_iter(
            <[u8]>::iter(&[$($bit),*]).map(|&bit| bit != 0)
        )
    };
}

impl BitVec {
    /// Creates an empty vector without allocating.
    #[must_use]
    #[inline]
    pub const fn new() -> Self {
        Self {
            words: Vec::new(),
            len: 0,
        }
    }

    /// Creates an empty vector with room for `bits` bits.
    #[must_use]
    pub fn with_capacity(bits: usize) -> Self {
        Self {
            words: Vec::with_capacity(words_for(bits)),
            len: 0,
        }
    }

    /// Creates a vector of `len` equal bits.
    #[must_use]
    pub fn repeat(bit: bool, len: usize) -> Self {
        Self::from_source(Repeat::new(bit, len))
    }

    /// Creates a vector of `len` zeros.
    #[must_use]
    pub fn zeros(len: usize) -> Self {
        // Fresh memory from the system is already zero, so this does not touch it.
        Self {
            words: alloc::vec![0; words_for(len)],
            len,
        }
    }

    /// Creates a vector from the first `len` bits of `words`, lowest bit first.
    ///
    /// # Panics
    ///
    /// Panics if `words` has fewer than `len` bits.
    #[must_use]
    #[track_caller]
    pub fn from_words(mut words: Vec<Word>, len: usize) -> Self {
        assert!(words_for(len) <= words.len(), "not enough words");
        words.truncate(words_for(len));
        clear_tail(&mut words, len);

        Self { words, len }
    }

    /// Evaluates a sequence into a new vector.
    #[must_use]
    pub fn from_source<S: BitSource>(source: S) -> Self {
        let mut bits = Self::zeros(source.bit_len());
        crate::BitOpsMut::assign(&mut bits, source);

        bits
    }

    /// Returns the number of bits.
    #[must_use]
    #[inline]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Tests whether the vector has no bits. See [`BitOps::none`] for "no bit is set".
    #[must_use]
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns the number of bits that fit without reallocating.
    #[must_use]
    #[inline]
    pub fn capacity(&self) -> usize {
        self.words.capacity().saturating_mul(WORD_BITS)
    }

    /// Makes room for at least `additional` more bits.
    ///
    /// # Panics
    ///
    /// Panics if the new length would overflow `usize`.
    pub fn reserve(&mut self, additional: usize) {
        let words = words_for(self.grown(additional));

        self.words.reserve(words - self.words.len());
    }

    /// Releases unused capacity.
    pub fn shrink_to_fit(&mut self) {
        self.words.shrink_to_fit();
    }

    /// Returns the length after adding `additional` bits; panics on overflow.
    #[inline]
    #[track_caller]
    fn grown(&self, additional: usize) -> usize {
        self.len
            .checked_add(additional)
            .expect("the number of bits fits in usize")
    }

    /// Returns the words that store the bits, lowest bit first.
    #[must_use]
    #[inline]
    pub fn as_words(&self) -> &[Word] {
        &self.words
    }

    /// Returns the storage. Unused bits of the last word are zero.
    #[must_use]
    #[inline]
    pub fn into_words(self) -> Vec<Word> {
        self.words
    }

    /// Converts the vector to a fixed-length set.
    #[must_use]
    pub fn into_boxed(self) -> BitBox {
        BitBox::from(self)
    }

    /// Appends a bit. Amortized constant time.
    ///
    /// # Panics
    ///
    /// Panics if the new length would overflow `usize`.
    #[inline]
    pub fn push(&mut self, bit: bool) {
        let len = self.grown(1);

        if self.len.is_multiple_of(WORD_BITS) {
            self.words.push(0);
        }

        self.words[self.len / WORD_BITS] |= Word::from(bit) << (self.len % WORD_BITS);
        self.len = len;
    }

    /// Removes and returns the last bit. Constant time.
    #[inline]
    pub fn pop(&mut self) -> Option<bool> {
        let last = self.len.checked_sub(1)?;
        let bit = self.bit(last);
        self.truncate(last);

        Some(bit)
    }

    /// Writes the bit at `index`. Constant time.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    #[inline]
    #[track_caller]
    pub fn set(&mut self, index: usize, bit: bool) {
        check_index(index, self.len);
        let word = &mut self.words[index / WORD_BITS];
        *word = (*word & !bit_mask(index)) | (Word::from(bit) << (index % WORD_BITS));
    }

    /// Writes the bit at `index`. If the vector is too short, it first grows with zeros so
    /// that `index` becomes the last position.
    ///
    /// Constant time if the vector does not grow, else linear in the number of new bits, with
    /// the amortized allocation of [`push`](Self::push). Do not pass an untrusted `index`: a
    /// large one allocates `index / 8` bytes.
    ///
    /// ```
    /// use itsybitsy::{BitVec, prelude::*};
    ///
    /// let mut seen = BitVec::new();
    /// seen.grow_and_set(200, true);
    /// seen.grow_and_set(3, true);
    ///
    /// assert_eq!(seen.len(), 201);
    /// assert!(seen.iter_ones().eq([3, 200]));
    /// ```
    ///
    /// # Panics
    ///
    /// Panics if `index` is `usize::MAX`.
    pub fn grow_and_set(&mut self, index: usize, bit: bool) {
        if index >= self.len {
            let len = index.checked_add(1).expect("bit index overflows usize");
            self.resize(len, false);
        }

        self.set(index, bit);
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
        let word = &mut self.words[index / WORD_BITS];
        *word ^= bit_mask(index);

        *word & bit_mask(index) != 0
    }

    /// Inserts a bit before `index` and moves the rest up by one. Linear in the bits moved.
    ///
    /// # Panics
    ///
    /// Panics if `index` is greater than the length.
    #[track_caller]
    pub fn insert(&mut self, index: usize, bit: bool) {
        assert!(index <= self.len, "bit index out of range");
        self.push(false);
        self.slice_mut(index..).shift_right(1);
        self.set(index, bit);
    }

    /// Removes the bit at `index`, moves the rest down by one and returns the bit.
    ///
    /// Linear in the bits moved.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    #[track_caller]
    pub fn remove(&mut self, index: usize) -> bool {
        check_index(index, self.len);
        let bit = self.bit(index);
        self.slice_mut(index..).shift_left(1);
        self.truncate(self.len - 1);

        bit
    }

    /// Removes the bit at `index`, replaces it with the last one and returns it.
    ///
    /// Constant time, but does not keep the order.
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of range.
    #[track_caller]
    pub fn swap_remove(&mut self, index: usize) -> bool {
        check_index(index, self.len);
        let bit = self.bit(index);
        let last = self.bit(self.len - 1);
        self.set(index, last);
        self.truncate(self.len - 1);

        bit
    }

    /// Shortens the vector to `len` bits. Does nothing if it is not longer than that.
    #[inline]
    pub fn truncate(&mut self, len: usize) {
        if len < self.len {
            self.words.truncate(words_for(len));
            self.len = len;
            clear_tail(&mut self.words, len);
        }
    }

    /// Removes all bits and keeps the capacity.
    #[inline]
    pub fn clear(&mut self) {
        self.truncate(0);
    }

    /// Changes the length to `len`, filling new positions with `bit`.
    pub fn resize(&mut self, len: usize, bit: bool) {
        match len.checked_sub(self.len) {
            Some(additional) => self.extend_from_source(Repeat::new(bit, additional)),
            None => self.truncate(len),
        }
    }

    /// Appends all bits of `source`.
    ///
    /// # Panics
    ///
    /// Panics if the new length would overflow `usize`.
    pub fn extend_from_source<S: BitSource>(&mut self, source: S) {
        let start = self.len;
        self.len = self.grown(source.bit_len());
        self.words.resize(words_for(self.len), 0);

        self.slice_mut(start..).copy_from(source);
    }

    /// Removes the bits from `at` on and returns them.
    ///
    /// # Panics
    ///
    /// Panics if `at` is greater than the length.
    #[must_use = "use `truncate` to discard the bits"]
    #[track_caller]
    pub fn split_off(&mut self, at: usize) -> Self {
        let tail = self.slice(at..).to_bitvec();
        self.truncate(at);

        tail
    }

    /// Borrows the bits in `range` as a view. Constant time; pass `..` for all bits.
    ///
    /// # Panics
    ///
    /// Panics if the range is reversed or out of range.
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn slice<R: RangeBounds<usize>>(&self, range: R) -> BitView<'_, Word, Lsb0> {
        View::new(&self.words[..]).slice(..self.len).slice(range)
    }

    /// Borrows the bits in `range` for writing. Constant time; pass `..` for all bits.
    ///
    /// # Panics
    ///
    /// Panics if the range is reversed or out of range.
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn slice_mut<R: RangeBounds<usize>>(&mut self, range: R) -> BitViewMut<'_, Word, Lsb0> {
        View::new(&mut self.words[..])
            .slice(..self.len)
            .slice(range)
    }
}

impl From<BitBox> for BitVec {
    fn from(bits: BitBox) -> Self {
        let len = bits.capacity();

        Self {
            words: bits.into_words().into_vec(),
            len,
        }
    }
}

impl fmt::Debug for BitVec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt_bits(self, f)
    }
}

impl Index<usize> for BitVec {
    type Output = bool;

    /// Returns the bit at `index`; panics if it is out of range.
    #[inline]
    #[track_caller]
    fn index(&self, index: usize) -> &bool {
        if self.bit(index) { &true } else { &false }
    }
}

impl Extend<bool> for BitVec {
    fn extend<I: IntoIterator<Item = bool>>(&mut self, iter: I) {
        let iter = iter.into_iter();
        self.reserve(iter.size_hint().0);

        for bit in iter {
            self.push(bit);
        }
    }
}

impl FromIterator<bool> for BitVec {
    fn from_iter<I: IntoIterator<Item = bool>>(iter: I) -> Self {
        let mut bits = Self::new();
        bits.extend(iter);

        bits
    }
}

impl BitSource for BitVec {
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
        self.words[index]
    }

    #[expect(
        clippy::inline_always,
        reason = "must inherit the caller's target features"
    )]
    #[inline(always)]
    fn block(&self, index: usize) -> Block {
        block_of(&self.words, index)
    }
}

impl BitSink for BitVec {
    #[inline]
    fn set_word(&mut self, index: usize, value: Word, mask: Word) {
        let word = &mut self.words[index];
        *word = (*word & !mask) | (value & mask);
    }

    #[inline]
    fn as_words_mut(&mut self) -> Option<&mut [Word]> {
        Some(&mut self.words)
    }
}

impl_operators!(['a,] &'a BitVec);
impl_assign_operators!([] BitVec);
