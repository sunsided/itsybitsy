//! In-place operations: assignment and state transitions.

use crate::expr::Repeat;
use crate::kernel::{self, Combine, Effects};
use crate::source::{BitSink, BitSource};
use crate::word::{Word, check_lengths};

/// In-place operations for every [`BitSink`].
///
/// The transition methods implement the add/delete effects of planning actions. Each makes
/// one pass and allocates nothing:
///
/// ```
/// use itsybitsy::{BitSet, bitset, prelude::*};
///
/// let mut state: BitSet![64] = bitset![64; 1, 2, 3];
/// let adds: BitSet![64] = bitset![64; 3, 4];
/// let deletes: BitSet![64] = bitset![64; 1, 9];
///
/// // Only facts that really changed are reported: 3 was already set, 9 was already clear.
/// let changes = state.apply_delta(&adds, &deletes);
/// assert_eq!(state, bitset![64; 2, 3, 4]);
/// assert!(changes.iter_ones().eq([1, 4]));
///
/// // Applying the changes again undoes the transition.
/// state ^= &changes;
/// assert_eq!(state, bitset![64; 1, 2, 3]);
/// ```
pub trait BitOpsMut: BitSink {
    /// Overwrites all bits with those of `source`.
    ///
    /// # Panics
    ///
    /// Panics if the lengths differ.
    #[inline]
    #[track_caller]
    fn assign<S: BitSource>(&mut self, source: S) {
        self.combine(source, |_, new| new);
    }

    /// Sets all bits to `value`.
    #[inline]
    fn fill(&mut self, value: bool) {
        self.assign(Repeat::new(value, self.bit_len()));
    }

    /// Replaces each word with `function(old, new)`, where `new` comes from `source`.
    ///
    /// The function must treat each bit on its own: how bits are grouped into words is not
    /// part of the contract.
    ///
    /// # Panics
    ///
    /// Panics if the lengths differ.
    #[inline]
    #[track_caller]
    fn combine<S: BitSource, F: Fn(Word, Word) -> Word>(&mut self, source: S, function: F) {
        check_lengths(self.bit_len(), source.bit_len());

        kernel::update(self, Combine(source, function));
    }

    /// Clears the bits set in `deletes`, then sets those set in `adds`.
    ///
    /// A bit in both ends up set.
    ///
    /// # Panics
    ///
    /// Panics if the lengths differ.
    #[inline]
    #[track_caller]
    fn apply_effects<A: BitSource, D: BitSource>(&mut self, adds: A, deletes: D) {
        check_lengths(self.bit_len(), adds.bit_len());
        check_lengths(self.bit_len(), deletes.bit_len());

        kernel::update(self, Effects(adds, deletes));
    }

    /// Like [`apply_effects`](Self::apply_effects), and stores the changed bits in `changes`.
    ///
    /// The previous content of `changes` is overwritten, so search loops can reuse it.
    ///
    /// # Panics
    ///
    /// Panics if the lengths differ.
    #[inline]
    #[track_caller]
    fn apply_delta_into<A, D, C>(&mut self, adds: A, deletes: D, changes: &mut C)
    where
        A: BitSource,
        D: BitSource,
        C: BitSink + ?Sized,
    {
        check_lengths(self.bit_len(), adds.bit_len());
        check_lengths(self.bit_len(), deletes.bit_len());

        kernel::update_delta(self, changes, Effects(adds, deletes));
    }

    /// Like [`apply_effects`](Self::apply_effects), and returns the changed bits.
    ///
    /// For heap-allocated types this allocates the result; see
    /// [`apply_delta_into`](Self::apply_delta_into) to reuse one.
    ///
    /// # Panics
    ///
    /// Panics if the lengths differ.
    #[must_use = "use `apply_effects` if the changes are not needed"]
    #[inline]
    #[track_caller]
    fn apply_delta<A: BitSource, D: BitSource>(&mut self, adds: A, deletes: D) -> Self
    where
        Self: Clone,
    {
        let mut changes = self.clone();
        self.apply_delta_into(adds, deletes, &mut changes);

        changes
    }
}

impl<S: BitSink + ?Sized> BitOpsMut for S {}
