//! The kinds of borrowed memory a view can sit on.

use core::cell::Cell;
use core::ops::Range;

use crate::store::{BitStore, Sealed};
use crate::word::Word;

/// Borrowed integer memory that can be read element by element.
///
/// Implemented for `&[T]`, `&mut [T]` and `&[Cell<T>]`. This trait is sealed.
pub trait Memory: Sealed + Sized {
    /// The integer type of the elements.
    type Element: BitStore;

    /// Number of elements.
    fn size(&self) -> usize;

    /// Reads the element at `index`.
    fn read(&self, index: usize) -> Self::Element;

    /// Keeps only the elements in `range`.
    #[must_use]
    fn narrow(self, range: Range<usize>) -> Self;

    /// Returns the elements as words if they are plain [`Word`]s.
    fn as_words(&self) -> Option<&[Word]>;
}

/// Borrowed integer memory that can also be written. This trait is sealed.
pub trait MemoryMut: Memory {
    /// Overwrites the element at `index`.
    fn write(&mut self, index: usize, element: Self::Element);

    /// Returns the elements as words if they are plain [`Word`]s.
    fn as_words_mut(&mut self) -> Option<&mut [Word]>;
}

impl<T: BitStore> Sealed for &[T] {}

impl<T: BitStore> Memory for &[T] {
    type Element = T;

    #[inline]
    fn size(&self) -> usize {
        self.len()
    }

    #[inline]
    fn read(&self, index: usize) -> T {
        self[index]
    }

    #[inline]
    fn narrow(self, range: Range<usize>) -> Self {
        &self[range]
    }

    #[inline]
    fn as_words(&self) -> Option<&[Word]> {
        T::as_words(self)
    }
}

impl<T: BitStore> Sealed for &mut [T] {}

impl<T: BitStore> Memory for &mut [T] {
    type Element = T;

    #[inline]
    fn size(&self) -> usize {
        self.len()
    }

    #[inline]
    fn read(&self, index: usize) -> T {
        self[index]
    }

    #[inline]
    fn narrow(self, range: Range<usize>) -> Self {
        &mut self[range]
    }

    #[inline]
    fn as_words(&self) -> Option<&[Word]> {
        T::as_words(self)
    }
}

impl<T: BitStore> MemoryMut for &mut [T] {
    #[inline]
    fn write(&mut self, index: usize, element: T) {
        self[index] = element;
    }

    #[inline]
    fn as_words_mut(&mut self) -> Option<&mut [Word]> {
        T::as_words_mut(self)
    }
}

impl<T: BitStore> Sealed for &[Cell<T>] {}

impl<T: BitStore> Memory for &[Cell<T>] {
    type Element = T;

    #[inline]
    fn size(&self) -> usize {
        self.len()
    }

    #[inline]
    fn read(&self, index: usize) -> T {
        self[index].get()
    }

    #[inline]
    fn narrow(self, range: Range<usize>) -> Self {
        &self[range]
    }

    #[inline]
    fn as_words(&self) -> Option<&[Word]> {
        None
    }
}

impl<T: BitStore> MemoryMut for &[Cell<T>] {
    #[inline]
    fn write(&mut self, index: usize, element: T) {
        self[index].set(element);
    }

    #[inline]
    fn as_words_mut(&mut self) -> Option<&mut [Word]> {
        None
    }
}
