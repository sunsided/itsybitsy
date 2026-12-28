//! Bloom filters that support removal.

use alloc::boxed::Box;
use alloc::vec;
use core::hash::{BuildHasher, Hash};

use super::{plan, positions};

/// Largest value of a counter. A counter that reaches it stays there, because the filter no
/// longer knows how many values use it.
const STUCK: u8 = 15;

/// An approximate set like [`BloomFilter`](crate::BloomFilter) that can also remove values.
///
/// It has a 4-bit counter where a `BloomFilter` has one bit, so it needs four times the
/// memory. The rate of false positives is the same.
///
/// Remove only values that you inserted. If you remove another value that the filter reports
/// by mistake, the filter can lose values that are still in it.
///
/// ```
/// # #[cfg(feature = "std")] {
/// use itsybitsy::CountingBloomFilter;
///
/// let mut sessions = CountingBloomFilter::new(1000, 0.01);
/// sessions.insert("alice");
/// sessions.insert("bob");
///
/// assert!(sessions.remove("alice"));
/// assert!(sessions.may_contain("bob"));
/// # }
/// ```
#[derive(Clone, Debug)]
pub struct CountingBloomFilter<S> {
    /// Two counters per byte, the one with the even position in the low half.
    counters: Box<[u8]>,
    /// Number of counters in use. Never zero.
    len: usize,
    /// Number of counters that each value increments. At least 1.
    probes: u32,
    /// Creates the hash function.
    hasher: S,
}

#[cfg(feature = "std")]
impl CountingBloomFilter<std::hash::RandomState> {
    /// Creates an empty filter for `items` values and a rate of false positives, with a
    /// randomly seeded hash function.
    ///
    /// # Panics
    ///
    /// Panics if `rate` is not between 0 and 1, both exclusive, or if the filter would have
    /// more than `usize::MAX` counters.
    #[must_use]
    #[track_caller]
    pub fn new(items: usize, rate: f64) -> Self {
        Self::with_hasher(items, rate, std::hash::RandomState::new())
    }
}

impl<S: BuildHasher> CountingBloomFilter<S> {
    /// Creates an empty filter for `items` values that uses `hasher`.
    ///
    /// `items` is the largest number of values that the filter holds at the same time. See
    /// [`BloomFilter::with_hasher`](crate::BloomFilter::with_hasher) for the size and the
    /// choice of the hash function.
    ///
    /// # Panics
    ///
    /// Panics if `rate` is not between 0 and 1, both exclusive, or if the filter would have
    /// more than `usize::MAX` counters.
    #[must_use]
    #[track_caller]
    pub fn with_hasher(items: usize, rate: f64, hasher: S) -> Self {
        let (probes, len) = plan(items, rate);

        Self {
            counters: vec![0; len.div_ceil(2)].into_boxed_slice(),
            len,
            probes,
            hasher,
        }
    }

    /// Adds a value. Returns `true` if it was certainly missing before.
    ///
    /// The filter counts how often a value was added. It must be removed as often.
    pub fn insert<T: Hash + ?Sized>(&mut self, value: &T) -> bool {
        let mut missing = false;

        for position in positions(&self.hasher, self.probes, self.len, value) {
            let count = self.count(position);
            missing |= count == 0;

            if count < STUCK {
                self.set_count(position, count + 1);
            }
        }

        missing
    }

    /// Removes a value that was added before. Returns `false` and changes nothing if the
    /// value was certainly missing.
    ///
    /// If the value was never added, but the filter reports it by mistake, this returns
    /// `true` and can make the filter lose other values.
    ///
    /// A counter that reached 15 stays there. This is very unlikely with a good hash function
    /// and distinct values. It never loses a value, but the bits of removed values can remain.
    pub fn remove<T: Hash + ?Sized>(&mut self, value: &T) -> bool {
        if !self.may_contain(value) {
            return false;
        }

        for position in positions(&self.hasher, self.probes, self.len, value) {
            let count = self.count(position);

            // Zero is possible for a value that was never added, if its positions repeat.
            if (1..STUCK).contains(&count) {
                self.set_count(position, count - 1);
            }
        }

        true
    }

    /// Tests for a value. `false` is certain if only added values were removed. `true` can be
    /// a false positive.
    #[must_use]
    pub fn may_contain<T: Hash + ?Sized>(&self, value: &T) -> bool {
        positions(&self.hasher, self.probes, self.len, value)
            .all(|position| self.count(position) > 0)
    }
}

impl<S> CountingBloomFilter<S> {
    /// Returns the number of counters that each value increments.
    #[must_use]
    #[inline]
    pub const fn probes(&self) -> u32 {
        self.probes
    }

    /// Tests whether all counters are zero.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.counters.iter().all(|&pair| pair == 0)
    }

    /// Removes all values. Keeps the size and the hash function.
    pub fn clear(&mut self) {
        self.counters.fill(0);
    }

    /// Reads a counter.
    fn count(&self, position: usize) -> u8 {
        (self.counters[position / 2] >> shift(position)) & STUCK
    }

    /// Writes a counter. `count` is at most [`STUCK`].
    fn set_count(&mut self, position: usize, count: u8) {
        let pair = &mut self.counters[position / 2];
        *pair = (*pair & !(STUCK << shift(position))) | (count << shift(position));
    }
}

impl<S: BuildHasher, T: Hash> Extend<T> for CountingBloomFilter<S> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, iter: I) {
        for value in iter {
            self.insert(&value);
        }
    }
}

/// Returns how far a counter is shifted in its byte.
const fn shift(position: usize) -> u32 {
    if position.is_multiple_of(2) { 0 } else { 4 }
}
