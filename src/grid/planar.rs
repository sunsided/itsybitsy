//! Geometry of two-dimensional grids.

use core::iter::FusedIterator;

use super::BitGrid;
use crate::effects::BitOpsMut;
use crate::word::{WORD_BITS, Word, bit_mask, low_mask, words_for};

impl BitGrid<2> {
    /// Returns the number of rows.
    #[must_use]
    #[inline]
    pub const fn height(&self) -> usize {
        self.shape[0]
    }

    /// Returns the number of columns.
    #[must_use]
    #[inline]
    pub const fn width(&self) -> usize {
        self.shape[1]
    }

    /// Iterates over the bits of column `x` from top to bottom.
    ///
    /// Reads one word per row. Use [`transposed`](Self::transposed) to work on many columns.
    ///
    /// # Panics
    ///
    /// Panics if `x` is out of range.
    #[inline]
    #[track_caller]
    pub fn column(&self, x: usize) -> Column<'_> {
        assert!(x < self.width(), "grid coordinate out of range");

        Column {
            words: self.words.get(x / WORD_BITS..).unwrap_or_default(),
            stride: self.stride(),
            mask: bit_mask(x),
        }
    }

    /// Returns the grid mirrored at its main diagonal: `[y, x]` becomes `[x, y]`.
    ///
    /// Works on square tiles one word wide.
    #[must_use]
    pub fn transposed(&self) -> Self {
        let mut result = Self::new([self.width(), self.height()]);

        if self.is_empty() {
            return result;
        }

        for tile_y in 0..words_for(self.height()) {
            for tile_x in 0..self.stride() {
                let mut tile = self.tile(tile_y, tile_x);
                transpose_tile(&mut tile);
                result.put_tile(tile_x, tile_y, &tile);
            }
        }

        result
    }

    /// Reads the square tile whose top left bit is at `[tile_y, tile_x] * WORD_BITS`.
    ///
    /// Rows below the grid are zero.
    fn tile(&self, tile_y: usize, tile_x: usize) -> [Word; WORD_BITS] {
        let mut tile = [0; WORD_BITS];
        let rows = self
            .words
            .chunks_exact(self.stride())
            .skip(tile_y * WORD_BITS);

        for (target, row) in tile.iter_mut().zip(rows) {
            *target = row[tile_x];
        }

        tile
    }

    /// Writes a square tile; the reverse of [`tile`](Self::tile). Drops rows below the grid.
    fn put_tile(&mut self, tile_y: usize, tile_x: usize, tile: &[Word; WORD_BITS]) {
        let stride = self.stride();
        let rows = self.words.chunks_exact_mut(stride).skip(tile_y * WORD_BITS);

        for (row, &source) in rows.zip(tile) {
            row[tile_x] = source;
        }
    }

    /// Returns the grid moved by `down` rows and `right` columns; negative values move it up
    /// and left. Bits that leave the grid are lost, and zeros move in.
    #[must_use]
    pub fn shifted(&self, down: isize, right: isize) -> Self {
        let mut result = Self::new(self.shape);
        let distance = down.unsigned_abs();

        for source in 0..self.stored_rows().saturating_sub(distance) {
            let (from, to) = if down >= 0 {
                (source, source + distance)
            } else {
                (source + distance, source)
            };

            let mut row = result.row_mut(&[to]);
            row.assign(self.row(&[from]));

            if right >= 0 {
                row.shift_right(right.unsigned_abs());
            } else {
                row.shift_left(right.unsigned_abs());
            }
        }

        result
    }
}

/// Mirrors a square tile at its main diagonal by swapping ever smaller blocks.
fn transpose_tile(tile: &mut [Word; WORD_BITS]) {
    let mut size = WORD_BITS / 2;
    let mut mask = low_mask(size);

    while size > 0 {
        for row in 0..WORD_BITS {
            if row & size == 0 {
                let swapped = ((tile[row] >> size) ^ tile[row + size]) & mask;
                tile[row] ^= swapped << size;
                tile[row + size] ^= swapped;
            }
        }

        size /= 2;
        mask ^= mask << size;
    }
}

/// Iterator over the bits of one column. Created by [`BitGrid::column`].
#[derive(Clone, Debug)]
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct Column<'a> {
    /// Storage from the word of the next bit on.
    words: &'a [Word],
    /// Number of words between two rows, not zero.
    stride: usize,
    /// Selects the column inside its words.
    mask: Word,
}

impl Iterator for Column<'_> {
    type Item = bool;

    #[inline]
    fn next(&mut self) -> Option<bool> {
        let word = self.words.first()?;
        self.words = self.words.get(self.stride..).unwrap_or_default();

        Some(word & self.mask != 0)
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.words.len().div_ceil(self.stride);

        (len, Some(len))
    }
}

impl ExactSizeIterator for Column<'_> {}

impl FusedIterator for Column<'_> {}
