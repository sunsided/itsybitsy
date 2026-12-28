//! Bits arranged in two or more dimensions.

mod morphology;
mod planar;

use alloc::vec::Vec;
use core::fmt;
use core::ops::{BitAndAssign, BitOrAssign, BitXorAssign};

pub use morphology::Neighborhood;
pub use planar::Column;

use crate::kernel::{self, Combine};
use crate::ops::BitOps;
use crate::order::Lsb0;
use crate::source::BitSource;
use crate::view::{BitView, BitViewMut, View};
use crate::word::{WORD_BITS, Word, bit_mask, check_lengths, tail_mask, words_for};

/// A dense grid of bits with `D` dimensions.
///
/// The shape lists the extents from the slowest to the fastest changing axis, so a
/// two-dimensional grid has the shape `[height, width]` and the coordinates `[y, x]`. Runs
/// along the last axis are called rows. Each row starts at a word boundary, which keeps row
/// operations aligned at the cost of up to one unused word fraction per row.
///
/// ```
/// use itsybitsy::{grid::{BitGrid, Neighborhood}, prelude::*};
///
/// let mut image = BitGrid::new([5, 7]);
/// image.set([2, 3], true);
///
/// let grown = image.dilated(Neighborhood::Four);
/// assert_eq!(grown.count_ones(), 5);
/// assert!(grown.row(&[2]).iter_ones().eq([2, 3, 4]));
/// assert_eq!(grown.eroded(Neighborhood::Four), image);
/// ```
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct BitGrid<const D: usize> {
    /// The rows, one after the other. Unused bits at the end of each row are always zero.
    words: Vec<Word>,
    /// Extent of each axis, slowest first.
    shape: [usize; D],
}

impl<const D: usize> BitGrid<D> {
    /// Creates a grid of zeros.
    ///
    /// # Panics
    ///
    /// Panics if `D` is zero or if the number of bits does not fit in `usize`.
    #[must_use]
    #[track_caller]
    pub fn new(shape: [usize; D]) -> Self {
        let words = Self::word_count(shape).expect("the number of bits fits in usize");

        Self {
            words: alloc::vec![0; words],
            shape,
        }
    }

    /// Creates a grid and sets each bit to `function(coordinates)`.
    ///
    /// # Panics
    ///
    /// Panics under the same conditions as [`new`](Self::new).
    #[must_use]
    #[track_caller]
    pub fn from_fn(shape: [usize; D], mut function: impl FnMut([usize; D]) -> bool) -> Self {
        let mut grid = Self::new(shape);

        for row in 0..grid.stored_rows() {
            let mut coordinates = grid.row_coordinates(row);

            for column in 0..grid.row_len() {
                coordinates[D - 1] = column;

                if function(coordinates) {
                    grid.set(coordinates, true);
                }
            }
        }

        grid
    }

    /// Returns the number of words for `shape`, or `None` if the bits overflow `usize`.
    pub(crate) fn word_count(shape: [usize; D]) -> Option<usize> {
        const { assert!(D > 0, "a grid needs at least one dimension") };
        // Also rejects shapes like [usize::MAX, 2, 0], whose extents cannot be multiplied.
        shape
            .iter()
            .try_fold(1_usize, |bits, &extent| bits.checked_mul(extent))?;
        let stride = words_for(shape[D - 1]);
        let words = shape[..D - 1]
            .iter()
            .try_fold(stride, |words, &extent| words.checked_mul(extent))?;

        words.checked_mul(WORD_BITS).map(|_| words)
    }

    /// Returns the extents, slowest axis first.
    #[must_use]
    #[inline]
    pub const fn shape(&self) -> [usize; D] {
        self.shape
    }

    /// Returns the number of bits.
    #[must_use]
    #[inline]
    pub fn len(&self) -> usize {
        self.shape.iter().product()
    }

    /// Tests whether the grid has no bits at all. See [`none`](Self::none) for "no bit is set".
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Returns the number of bits in a row, the extent of the last axis.
    #[must_use]
    #[inline]
    pub const fn row_len(&self) -> usize {
        self.shape[D - 1]
    }

    /// Returns the number of rows.
    #[must_use]
    #[inline]
    pub fn row_count(&self) -> usize {
        self.shape[..D - 1].iter().product()
    }

    /// Returns the number of rows that have bits.
    ///
    /// Zero for rows of length zero, however many there are: a shape from untrusted input
    /// must not cause a long loop over nothing.
    #[inline]
    pub(crate) fn stored_rows(&self) -> usize {
        self.words.len().checked_div(self.stride()).unwrap_or(0)
    }

    /// Returns the number of words between the starts of two rows.
    #[inline]
    const fn stride(&self) -> usize {
        words_for(self.row_len())
    }

    /// Returns the coordinates of the first bit in the row with the given number.
    fn row_coordinates(&self, row: usize) -> [usize; D] {
        let mut coordinates = [0; D];
        let mut rest = row;

        for axis in (0..D - 1).rev() {
            coordinates[axis] = rest % self.shape[axis];
            rest /= self.shape[axis];
        }

        coordinates
    }

    /// Converts all coordinates but the last to a row number.
    ///
    /// Panics if there are not `D - 1` of them or if one is out of range.
    #[inline]
    #[track_caller]
    fn row_number(&self, coordinates: &[usize]) -> usize {
        assert!(coordinates.len() == D - 1, "wrong number of coordinates");
        let mut row = 0;

        for (&coordinate, &extent) in coordinates.iter().zip(&self.shape) {
            assert!(coordinate < extent, "grid coordinate out of range");
            row = row * extent + coordinate;
        }

        row
    }

    /// Returns the word index of the bit at `coordinates`; panics if it is out of range.
    #[inline]
    #[track_caller]
    fn word_index(&self, coordinates: [usize; D]) -> usize {
        let column = coordinates[D - 1];
        assert!(column < self.row_len(), "grid coordinate out of range");

        self.row_number(&coordinates[..D - 1]) * self.stride() + column / WORD_BITS
    }

    /// Tests whether `coordinates` lie inside the grid.
    #[must_use]
    #[inline]
    pub fn in_bounds(&self, coordinates: [usize; D]) -> bool {
        coordinates
            .iter()
            .zip(&self.shape)
            .all(|(c, extent)| c < extent)
    }

    /// Returns the bit at `coordinates`, or `None` outside the grid. Constant time.
    #[must_use]
    #[inline]
    pub fn get(&self, coordinates: [usize; D]) -> Option<bool> {
        self.in_bounds(coordinates)
            .then(|| self.words[self.word_index(coordinates)] & bit_mask(coordinates[D - 1]) != 0)
    }

    /// Writes the bit at `coordinates`. Constant time.
    ///
    /// # Panics
    ///
    /// Panics if the coordinates are outside the grid.
    #[inline]
    #[track_caller]
    pub fn set(&mut self, coordinates: [usize; D], bit: bool) {
        let index = self.word_index(coordinates);
        let mask = bit_mask(coordinates[D - 1]);

        if bit {
            self.words[index] |= mask;
        } else {
            self.words[index] &= !mask;
        }
    }

    /// Borrows the row selected by all coordinates but the last.
    ///
    /// # Panics
    ///
    /// Panics if the number of coordinates is not `D - 1` or if one is out of range.
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn row(&self, coordinates: &[usize]) -> BitView<'_, Word, Lsb0> {
        let start = self.row_number(coordinates) * self.stride();

        View::new(&self.words[start..start + self.stride()]).slice(..self.row_len())
    }

    /// Borrows the row selected by all coordinates but the last for writing.
    ///
    /// # Panics
    ///
    /// Panics if the number of coordinates is not `D - 1` or if one is out of range.
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn row_mut(&mut self, coordinates: &[usize]) -> BitViewMut<'_, Word, Lsb0> {
        self.row_mut_at(self.row_number(coordinates))
    }

    /// Borrows the row with the given number for writing.
    #[inline]
    pub(crate) fn row_mut_at(&mut self, row: usize) -> BitViewMut<'_, Word, Lsb0> {
        let (stride, len) = (self.stride(), self.row_len());
        let start = row * stride;

        View::new(&mut self.words[start..start + stride]).slice(..len)
    }

    /// Iterates over all rows in storage order.
    pub fn rows(&self) -> impl ExactSizeIterator<Item = BitView<'_, Word, Lsb0>> {
        let stride = self.stride();

        (0..self.row_count()).map(move |row| {
            View::new(&self.words[row * stride..][..stride]).slice(..self.row_len())
        })
    }

    /// Iterates over the coordinates of all set bits in storage order.
    pub fn iter_ones(&self) -> impl Iterator<Item = [usize; D]> {
        (0..self.stored_rows()).flat_map(move |row| {
            let stride = self.stride();
            let mut coordinates = self.row_coordinates(row);

            crate::iter::Ones::new(View::<_, Lsb0>::new(&self.words[row * stride..][..stride])).map(
                move |column| {
                    coordinates[D - 1] = column;

                    coordinates
                },
            )
        })
    }

    /// Views the storage, including the unused zeros at the end of each row.
    ///
    /// Grids of the same shape can be combined in lazy expressions through this view. Its
    /// positions are not grid coordinates. Negations also set the unused bits; assign the
    /// result with [`assign`](Self::assign), which clears them, before counting.
    #[must_use]
    #[inline]
    pub fn storage(&self) -> BitView<'_, Word, Lsb0> {
        View::new(&self.words[..])
    }

    /// Overwrites the grid with an expression over the [`storage`](Self::storage) of grids.
    ///
    /// ```
    /// use itsybitsy::grid::BitGrid;
    ///
    /// let a = BitGrid::from_fn([3, 5], |[y, x]| x > y);
    /// let b = BitGrid::from_fn([3, 5], |[_, x]| x == 4);
    /// let mut c = BitGrid::new([3, 5]);
    /// c.assign(!(a.storage() ^ b.storage()));
    ///
    /// assert_eq!(c.count_ones(), 15 - (a.count_ones() - 3));
    /// ```
    ///
    /// # Panics
    ///
    /// Panics if the length of `source` is not that of the storage.
    #[track_caller]
    pub fn assign<S: BitSource>(&mut self, source: S) {
        self.combine(source, |_, new| new);
    }

    /// Combines the storage with `source` and clears the unused bits.
    #[track_caller]
    fn combine<S: BitSource>(&mut self, source: S, function: impl Fn(Word, Word) -> Word) {
        let bits = self.words.len() * WORD_BITS;
        check_lengths(bits, source.bit_len());
        kernel::update_words(&mut self.words, bits, Combine(source, function));
        self.clear_row_tails();
    }

    /// Clears the unused bits at the end of each row.
    fn clear_row_tails(&mut self) {
        let mask = tail_mask(self.row_len());
        let stride = self.stride();

        if mask != Word::MAX {
            for row in self.words.chunks_exact_mut(stride) {
                row[stride - 1] &= mask;
            }
        }
    }

    /// Panics unless both grids have the same shape.
    #[inline]
    #[track_caller]
    fn check_shape(&self, other: &Self) {
        assert!(self.shape == other.shape, "grid shapes differ");
    }

    /// Inverts all bits.
    pub fn invert(&mut self) {
        for word in &mut self.words {
            *word = !*word;
        }

        self.clear_row_tails();
    }

    /// Sets all bits to `value`.
    pub fn fill(&mut self, value: bool) {
        self.words.fill(if value { Word::MAX } else { 0 });
        self.clear_row_tails();
    }

    /// Counts the ones.
    #[must_use]
    pub fn count_ones(&self) -> usize {
        self.storage().count_ones()
    }

    /// Tests whether at least one bit is set. Stops early.
    #[must_use]
    pub fn any(&self) -> bool {
        self.storage().any()
    }

    /// Tests whether no bit is set. Stops early.
    #[must_use]
    pub fn none(&self) -> bool {
        !self.any()
    }

    /// Counts the positions set in both grids.
    ///
    /// # Panics
    ///
    /// Panics if the shapes differ.
    #[must_use]
    #[track_caller]
    pub fn intersection_count(&self, other: &Self) -> usize {
        self.check_shape(other);

        self.storage().intersection_count(other.storage())
    }

    /// Counts the positions where the grids differ.
    ///
    /// # Panics
    ///
    /// Panics if the shapes differ.
    #[must_use]
    #[track_caller]
    pub fn hamming_distance(&self, other: &Self) -> usize {
        self.check_shape(other);

        self.storage().hamming_distance(other.storage())
    }

    /// Tests whether any position is set in both grids. Stops early.
    ///
    /// # Panics
    ///
    /// Panics if the shapes differ.
    #[must_use]
    #[track_caller]
    pub fn intersects(&self, other: &Self) -> bool {
        self.check_shape(other);

        self.storage().intersects(other.storage())
    }

    /// Tests whether every set position is also set in `other`. Stops early.
    ///
    /// # Panics
    ///
    /// Panics if the shapes differ.
    #[must_use]
    #[track_caller]
    pub fn is_subset_of(&self, other: &Self) -> bool {
        self.check_shape(other);

        self.storage().is_subset_of(other.storage())
    }
}

impl<const D: usize> fmt::Debug for BitGrid<D> {
    /// Writes the shape and one line of `#` and `.` per row.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BitGrid {:?}", self.shape)?;

        for row in self.rows().take(self.stored_rows()) {
            writeln!(f)?;

            for bit in crate::iter::Bits::new(row) {
                f.write_str(if bit { "#" } else { "." })?;
            }
        }

        Ok(())
    }
}

impl<const D: usize> BitAndAssign<&Self> for BitGrid<D> {
    /// Keeps the bits set in both grids; panics if the shapes differ.
    #[track_caller]
    fn bitand_assign(&mut self, other: &Self) {
        self.check_shape(other);
        self.combine(other.storage(), |old, new| old & new);
    }
}

impl<const D: usize> BitOrAssign<&Self> for BitGrid<D> {
    /// Adds the bits set in `other`; panics if the shapes differ.
    #[track_caller]
    fn bitor_assign(&mut self, other: &Self) {
        self.check_shape(other);
        self.combine(other.storage(), |old, new| old | new);
    }
}

impl<const D: usize> BitXorAssign<&Self> for BitGrid<D> {
    /// Inverts the bits set in `other`; panics if the shapes differ.
    #[track_caller]
    fn bitxor_assign(&mut self, other: &Self) {
        self.check_shape(other);
        self.combine(other.storage(), |old, new| old ^ new);
    }
}
