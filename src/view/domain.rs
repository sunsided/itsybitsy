//! Decomposition of a view into partial and complete elements.

use super::BitView;
use crate::order::BitOrder;
use crate::store::BitStore;

/// An element that a view covers only in part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Partial<T> {
    /// The complete element, including bits outside the view.
    pub element: T,
    /// The bits of the element that belong to the view.
    pub mask: T,
}

/// The memory elements behind a view.
///
/// Created by [`BitView::domain`]. A view that lies strictly inside one element has only a
/// `head`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Domain<'a, T> {
    /// The first element, if the view starts or ends inside it.
    pub head: Option<Partial<T>>,
    /// The elements that belong to the view completely.
    pub body: &'a [T],
    /// The last element, if the view ends inside it and it is not the `head`.
    pub tail: Option<Partial<T>>,
}

impl<'a, T: BitStore, O: BitOrder> BitView<'a, T, O> {
    /// Splits the view into a partial head, complete elements and a partial tail.
    ///
    /// ```
    /// use itsybitsy::{Lsb0, prelude::*};
    ///
    /// let data = [0xFF_u8; 4];
    /// let domain = data.view_bits::<Lsb0>().slice(6..27).domain();
    ///
    /// assert_eq!(domain.head.unwrap().mask, 0b1100_0000);
    /// assert_eq!(domain.body.len(), 2);
    /// assert_eq!(domain.tail.unwrap().mask, 0b0000_0111);
    /// ```
    #[must_use]
    pub fn domain(self) -> Domain<'a, T> {
        let end = self.start + self.len;
        let has_head = self.len > 0 && (self.start > 0 || end < T::BITS);
        let has_tail = !end.is_multiple_of(T::BITS) && end > T::BITS;
        let complete = end / T::BITS;

        let head = has_head.then(|| self.partial(0, self.start, end.min(T::BITS)));
        let tail = has_tail.then(|| self.partial(complete, 0, end % T::BITS));
        let body_start = usize::from(has_head);

        Domain {
            head,
            body: &self.memory[body_start.min(complete)..complete],
            tail,
        }
    }

    /// Describes the bits `from..to` of the element at `index`.
    fn partial(&self, index: usize, from: usize, to: usize) -> Partial<T> {
        let mask = (u64::MAX >> (64 - (to - from))) << from;

        Partial {
            element: self.memory[index],
            mask: O::arrange(T::from_u64(mask)),
        }
    }
}
