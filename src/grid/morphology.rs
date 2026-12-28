//! Dilation, erosion and neighbour counts for two-dimensional grids.

use super::BitGrid;
use crate::word::{WORD_BITS, Word};

/// Which cells around a cell count as its neighbours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Neighborhood {
    /// The cells above, below, left and right.
    Four,
    /// The four direct neighbours and the four diagonal ones.
    Eight,
}

/// Returns `row` moved one column to the right (towards higher `x`), as word `index`.
#[inline]
fn from_left(row: &[Word], index: usize) -> Word {
    let carry = if index == 0 {
        0
    } else {
        row[index - 1] >> (WORD_BITS - 1)
    };

    row[index] << 1 | carry
}

/// Returns `row` moved one column to the left (towards lower `x`), as word `index`.
#[inline]
fn from_right(row: &[Word], index: usize) -> Word {
    let carry = row.get(index + 1).map_or(0, |next| next << (WORD_BITS - 1));

    row[index] >> 1 | carry
}

/// Three adjacent rows; rows outside the grid are `None` and count as zeros.
struct Rows<'a> {
    /// The row above.
    above: Option<&'a [Word]>,
    /// The row whose cells are computed.
    center: &'a [Word],
    /// The row below.
    below: Option<&'a [Word]>,
}

impl Rows<'_> {
    /// Combines word `index` of all cells in the neighbourhood, the centre included.
    ///
    /// `join` merges two neighbours; `outside` is the value of a missing row.
    #[inline]
    fn merge(
        &self,
        index: usize,
        neighborhood: Neighborhood,
        outside: Word,
        join: impl Fn(Word, Word) -> Word,
    ) -> Word {
        let horizontal = |row: &[Word]| {
            join(
                row[index],
                join(from_left(row, index), from_right(row, index)),
            )
        };
        let vertical = |row: Option<&[Word]>| {
            row.map_or(outside, |row| match neighborhood {
                Neighborhood::Four => row[index],
                Neighborhood::Eight => horizontal(row),
            })
        };

        join(
            horizontal(self.center),
            join(vertical(self.above), vertical(self.below)),
        )
    }
}

impl BitGrid<2> {
    /// Returns the grid with every cell set that is set or has a set neighbour.
    ///
    /// One pass, a word of cells at a time.
    #[must_use]
    pub fn dilated(&self, neighborhood: Neighborhood) -> Self {
        self.morph(|rows, index| rows.merge(index, neighborhood, 0, |a, b| a | b))
    }

    /// Returns the grid with only those cells set that are set and whose neighbours all are.
    ///
    /// Cells outside the grid count as cleared, so cells at the border are always eroded.
    /// One pass, a word of cells at a time.
    #[must_use]
    pub fn eroded(&self, neighborhood: Neighborhood) -> Self {
        self.morph(|rows, index| rows.merge(index, neighborhood, 0, |a, b| a & b))
    }

    /// Computes each word of a new grid from the three rows around it.
    fn morph(&self, function: impl Fn(&Rows<'_>, usize) -> Word) -> Self {
        let mut result = Self::new(self.shape);
        let stride = self.stride();

        if stride == 0 {
            return result;
        }

        let row = |y: usize| self.words.get(y * stride..(y + 1) * stride);

        for (y, target) in result.words.chunks_exact_mut(stride).enumerate() {
            let rows = Rows {
                above: y.checked_sub(1).and_then(row),
                center: &self.words[y * stride..(y + 1) * stride],
                below: row(y + 1),
            };

            for (index, word) in target.iter_mut().enumerate() {
                *word = function(&rows, index);
            }
        }

        result.clear_row_tails();

        result
    }

    /// Counts the set neighbours of the cell at `[y, x]`, without the cell itself.
    ///
    /// Cells outside the grid count as cleared.
    ///
    /// # Panics
    ///
    /// Panics if the coordinates are outside the grid.
    #[must_use]
    #[track_caller]
    pub fn neighbor_count(&self, [y, x]: [usize; 2], neighborhood: Neighborhood) -> usize {
        assert!(self.in_bounds([y, x]), "grid coordinate out of range");
        let is_neighbor = |down: usize, right: usize| match neighborhood {
            Neighborhood::Four => (down == 1) != (right == 1),
            Neighborhood::Eight => down != 1 || right != 1,
        };

        // Offsets are shifted by one: 1 is the cell's own row or column.
        (0..3)
            .flat_map(|down| (0..3).map(move |right| (down, right)))
            .filter(|&(down, right)| is_neighbor(down, right))
            .filter(|&(down, right)| {
                let above = (y + down).checked_sub(1);
                let left = (x + right).checked_sub(1);

                above.zip(left).and_then(|(y, x)| self.get([y, x])) == Some(true)
            })
            .count()
    }
}
