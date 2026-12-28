//! Integers packed into arbitrary bit ranges.

use super::{Memory, MemoryMut, View};
use crate::order::BitOrder;
use crate::store::{BitStore, Sealed};

/// An unsigned integer that can be loaded from and stored to a bit range.
///
/// Implemented for `u8` to `u128` and `usize`. This trait is sealed.
pub trait Field: Sealed + Copy {
    /// Width of the integer.
    const BITS: usize;

    /// The integer without set bits.
    const ZERO: Self;

    /// Places `value` at bit `shift`, which is less than the width.
    #[must_use]
    fn place(self, value: u64, shift: usize) -> Self;

    /// Moves the present bits up by `width` and puts `value` below them.
    #[must_use]
    fn append(self, value: u64, width: usize) -> Self;

    /// Returns up to 64 bits starting at bit `shift`, which is less than the width.
    fn extract(self, shift: usize) -> u64;
}

impl Sealed for u128 {}

/// Conversions between field types and the 64-bit pieces they are assembled from.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_lossless,
    reason = "pieces are masked to fit, and the macro covers wider and narrower types"
)]
mod casts {
    use super::Field;

    /// Implements [`Field`] with shifts and casts.
    macro_rules! impl_field {
        ($($type:ty)*) => {$(
            impl Field for $type {
                const BITS: usize = <$type>::BITS as usize;
                const ZERO: Self = 0;

                #[inline]
                fn place(self, value: u64, shift: usize) -> Self {
                    self | (value as Self) << shift
                }

                #[inline]
                fn append(self, value: u64, width: usize) -> Self {
                    self.unbounded_shl(width as u32) | value as Self
                }

                #[inline]
                fn extract(self, shift: usize) -> u64 {
                    (self >> shift) as u64
                }
            }
        )*};
    }

    impl_field!(u8 u16 u32 u64 u128 usize);
}

/// The part of a view that lies in one element.
struct Segment {
    /// Index of the element.
    index: usize,
    /// Distance of the segment from the least significant bit of the element.
    shift: usize,
    /// Number of bits, at least 1.
    width: usize,
}

impl Segment {
    /// Mask of the segment before shifting.
    #[inline]
    fn mask(&self) -> u64 {
        u64::MAX >> (64 - self.width)
    }
}

impl<M: Memory, O: BitOrder> View<M, O> {
    /// Describes the segment that starts at bit `position` of the view.
    #[inline]
    fn segment(&self, position: usize) -> Segment {
        let bits = M::Element::BITS;
        let from = (self.start + position) % bits;
        let to = (from + self.len - position).min(bits);

        Segment {
            index: (self.start + position) / bits,
            shift: if O::LSB_FIRST { from } else { bits - to },
            width: to - from,
        }
    }

    /// Reads the bits of a segment as an integer.
    #[inline]
    fn read_segment(&self, segment: &Segment) -> u64 {
        (self.memory.read(segment.index).to_u64() >> segment.shift) & segment.mask()
    }

    /// Panics unless the view fits in an `I`.
    #[inline]
    #[track_caller]
    fn check_field<I: Field>(&self) {
        assert!(
            self.len <= I::BITS,
            "the bit range is wider than the integer"
        );
    }

    /// Loads the bits as an integer whose first element is the least significant.
    ///
    /// Inside each element the bits keep their significance, whatever the bit order: the
    /// order only decides which bits the view covers. An empty view loads 0.
    ///
    /// ```
    /// use itsybitsy::{Lsb0, prelude::*};
    ///
    /// let data = [0x34_u8, 0x12];
    /// assert_eq!(data.view_bits::<Lsb0>().load_le::<u16>(), 0x1234);
    /// assert_eq!(data.view_bits::<Lsb0>().slice(4..12).load_le::<u8>(), 0x23);
    /// ```
    ///
    /// # Panics
    ///
    /// Panics if the view has more bits than `I`.
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn load_le<I: Field>(&self) -> I {
        self.check_field::<I>();
        let mut value = I::ZERO;
        let mut position = 0;

        while position < self.len {
            let segment = self.segment(position);
            value = value.place(self.read_segment(&segment), position);
            position += segment.width;
        }

        value
    }

    /// Loads the bits as an integer whose first element is the most significant.
    ///
    /// Inside each element the bits keep their significance, whatever the bit order. With
    /// [`Msb0`](crate::Msb0) this is how network protocols lay out their fields. An empty
    /// view loads 0.
    ///
    /// # Panics
    ///
    /// Panics if the view has more bits than `I`.
    #[must_use]
    #[inline]
    #[track_caller]
    pub fn load_be<I: Field>(&self) -> I {
        self.check_field::<I>();
        let mut value = I::ZERO;
        let mut position = 0;

        while position < self.len {
            let segment = self.segment(position);
            value = value.append(self.read_segment(&segment), segment.width);
            position += segment.width;
        }

        value
    }
}

impl<M: MemoryMut, O: BitOrder> View<M, O> {
    /// Overwrites the bits of a segment with the low bits of `value`.
    #[inline]
    fn write_segment(&mut self, segment: &Segment, value: u64) {
        let mask = segment.mask() << segment.shift;
        let old = self.memory.read(segment.index).to_u64();
        let new = (old & !mask) | ((value << segment.shift) & mask);

        self.memory.write(segment.index, BitStore::from_u64(new));
    }

    /// Stores the low bits of `value`, the least significant ones in the first element.
    ///
    /// Reverses [`load_le`](Self::load_le). Higher bits of `value` that do not fit in the
    /// view are ignored.
    ///
    /// # Panics
    ///
    /// Panics if the view has more bits than `I`.
    #[inline]
    #[track_caller]
    pub fn store_le<I: Field>(&mut self, value: I) {
        self.check_field::<I>();
        let mut position = 0;

        while position < self.len {
            let segment = self.segment(position);
            self.write_segment(&segment, value.extract(position));
            position += segment.width;
        }
    }

    /// Stores the low bits of `value`, the most significant ones in the first element.
    ///
    /// Reverses [`load_be`](Self::load_be). Higher bits of `value` that do not fit in the
    /// view are ignored.
    ///
    /// ```
    /// use itsybitsy::{Msb0, prelude::*};
    ///
    /// let mut packet = [0_u8; 3];
    /// packet.view_bits_mut::<Msb0>().slice_mut(3..15).store_be(0xABC_u16);
    ///
    /// assert_eq!(packet, [0b0001_0101, 0b0111_1000, 0]);
    /// ```
    ///
    /// # Panics
    ///
    /// Panics if the view has more bits than `I`.
    #[inline]
    #[track_caller]
    pub fn store_be<I: Field>(&mut self, value: I) {
        self.check_field::<I>();
        let mut position = 0;

        while position < self.len {
            let segment = self.segment(position);
            position += segment.width;
            self.write_segment(&segment, value.extract(self.len - position));
        }
    }
}
