//! Writable views that share memory.

use core::cell::Cell;

use super::{BitViewCell, BitViewMut, View};
use crate::order::BitOrder;
use crate::store::BitStore;

impl<'a, T: BitStore, O: BitOrder> BitViewMut<'a, T, O> {
    /// Turns the exclusive view into one that can be copied and split at any bit.
    ///
    /// ```
    /// use itsybitsy::{Lsb0, prelude::*};
    ///
    /// let mut data = [0_u8; 2];
    /// let (mut low, mut high) = data.view_bits_mut::<Lsb0>().into_cell().split_at(3);
    /// high.fill(true);
    /// low.set(1, true);
    ///
    /// assert_eq!(data, [0b1111_1010, 0xFF]);
    /// ```
    #[must_use]
    #[inline]
    pub fn into_cell(self) -> BitViewCell<'a, T, O> {
        View {
            memory: Cell::from_mut(self.memory).as_slice_of_cells(),
            start: self.start,
            len: self.len,
            order: self.order,
        }
    }
}
