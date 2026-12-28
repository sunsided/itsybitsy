//! Which bit of a memory element comes first.

use crate::store::{BitStore, Sealed};

/// Maps the logical position of a bit inside an element to its physical position.
///
/// The order only concerns bits inside one element. The significance of the elements in a
/// multi-element integer is chosen separately, by [`load_le`](crate::view::View::load_le) or
/// [`load_be`](crate::view::View::load_be).
///
/// This trait is sealed: [`Lsb0`] and [`Msb0`] are its only implementations.
pub trait BitOrder: Sealed + Copy + core::fmt::Debug + 'static {
    /// Whether bit 0 is the least significant bit.
    const LSB_FIRST: bool;

    /// Converts between memory order and least-significant-bit-first order.
    ///
    /// The conversion is its own inverse.
    #[must_use]
    fn arrange<T: BitStore>(element: T) -> T;
}

/// Bit 0 is the least significant bit of each element, as in shift arithmetic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Lsb0;

/// Bit 0 is the most significant bit of each element, as in most network protocol diagrams.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Msb0;

impl Sealed for Lsb0 {}

impl BitOrder for Lsb0 {
    const LSB_FIRST: bool = true;

    #[inline]
    fn arrange<T: BitStore>(element: T) -> T {
        element
    }
}

impl Sealed for Msb0 {}

impl BitOrder for Msb0 {
    const LSB_FIRST: bool = false;

    #[inline]
    fn arrange<T: BitStore>(element: T) -> T {
        element.reversed()
    }
}
