//! Bloom filters: small, approximate sets of arbitrary values.
//!
//! A Bloom filter never forgets a value, but it sometimes reports one that was never
//! inserted. In return it needs only a few bits per value, regardless of their size.
//!
//! ```
//! # #[cfg(feature = "std")] {
//! use itsybitsy::BloomFilter;
//!
//! // Room for 1000 values with about 1 % false positives.
//! let mut seen = BloomFilter::new(1000, 0.01);
//! seen.insert("apple");
//!
//! assert!(seen.may_contain("apple"));
//! assert!(seen.bits().capacity() < 11_000);
//! # }
//! ```

mod counting;

use core::hash::{BuildHasher, Hash};

use crate::boxed::BitBox;
use crate::effects::BitOpsMut;
use crate::ops::BitOps;

pub use counting::CountingBloomFilter;

/// An approximate set with false positives, but without false negatives.
///
/// `S` creates the hash function. With the `std` feature, [`new`](Self::new) uses the
/// randomly seeded default of the standard library. [`with_hasher`](Self::with_hasher) takes
/// any other, also without `std`.
///
/// Values cannot be removed: their bits can belong to other values too. Use
/// [`CountingBloomFilter`] if you need that.
#[derive(Clone, Debug)]
pub struct BloomFilter<S> {
    /// The filter bits. Never empty.
    bits: BitBox,
    /// Number of bits that each value sets. At least 1.
    probes: u32,
    /// Creates the hash function.
    hasher: S,
}

#[cfg(feature = "std")]
impl BloomFilter<std::hash::RandomState> {
    /// Creates an empty filter for `items` values and a rate of false positives.
    ///
    /// Each filter gets its own random seed. To [merge](Self::union_with) filters, clone an
    /// empty one.
    ///
    /// # Panics
    ///
    /// Panics if `rate` is not between 0 and 1, both exclusive, or if the filter would have
    /// more than `usize::MAX` bits.
    #[must_use]
    #[track_caller]
    pub fn new(items: usize, rate: f64) -> Self {
        Self::with_hasher(items, rate, std::hash::RandomState::new())
    }
}

impl<S: BuildHasher> BloomFilter<S> {
    /// Creates an empty filter for `items` values that uses `hasher`.
    ///
    /// The filter gets about `1.44 * log2(1 / rate)` bits per value, with the logarithm
    /// rounded up. With more than `items` values it still works, but the rate of false
    /// positives grows. An attacker who knows the hash function can also raise the rate, so
    /// use a randomly seeded one for untrusted values.
    ///
    /// # Panics
    ///
    /// Panics if `rate` is not between 0 and 1, both exclusive, or if the filter would have
    /// more than `usize::MAX` bits.
    #[must_use]
    #[track_caller]
    pub fn with_hasher(items: usize, rate: f64, hasher: S) -> Self {
        let (probes, bits) = plan(items, rate);

        Self {
            bits: BitBox::empty(bits),
            probes,
            hasher,
        }
    }

    /// Adds a value. Returns `true` if it was certainly missing before.
    ///
    /// Calls the hash function once and touches [`probes`](Self::probes) bits.
    pub fn insert<T: Hash + ?Sized>(&mut self, value: &T) -> bool {
        let mut missing = false;

        for position in positions(&self.hasher, self.probes, self.bits.capacity(), value) {
            missing |= self.bits.insert(position);
        }

        missing
    }

    /// Tests for a value. `false` is certain, `true` can be a false positive.
    ///
    /// Calls the hash function once and touches at most [`probes`](Self::probes) bits.
    #[must_use]
    pub fn may_contain<T: Hash + ?Sized>(&self, value: &T) -> bool {
        positions(&self.hasher, self.probes, self.bits.capacity(), value)
            .all(|position| self.bits.contains(position))
    }

    /// Adds all values of `other`.
    ///
    /// Both filters must use the same hash function. The check compares the hashes of one
    /// test value. It finds different seeds, but it cannot prove that two hash functions
    /// agree on all values. If they do not, the result can miss values of `other`.
    ///
    /// # Panics
    ///
    /// Panics if the filters differ in size, number of probes or hash function. Filters
    /// that are clones of each other always match.
    #[track_caller]
    pub fn union_with(&mut self, other: &Self) {
        assert!(
            self.probes == other.probes && self.bits.capacity() == other.bits.capacity(),
            "the filters have different sizes"
        );
        assert!(
            self.hasher.hash_one(PROBE_VALUE) == other.hasher.hash_one(PROBE_VALUE),
            "the filters use different hash functions"
        );
        self.bits |= &other.bits;
    }
}

impl<S> BloomFilter<S> {
    /// Returns the filter bits, for example to see how full the filter is.
    ///
    /// The filter reaches its planned rate of false positives when half of them are set.
    #[must_use]
    #[inline]
    pub const fn bits(&self) -> &BitBox {
        &self.bits
    }

    /// Returns the number of bits that each value sets.
    #[must_use]
    #[inline]
    pub const fn probes(&self) -> u32 {
        self.probes
    }

    /// Tests whether nothing was inserted.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bits.none()
    }

    /// Removes all values. Keeps the size and the hash function.
    pub fn clear(&mut self) {
        self.bits.fill(false);
    }
}

impl<S: BuildHasher, T: Hash> Extend<T> for BloomFilter<S> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, iter: I) {
        for value in iter {
            self.insert(&value);
        }
    }
}

/// Hashed by both sides of a union to find out whether their hash functions agree.
const PROBE_VALUE: u64 = 0x6974_7379_6269_7473;

/// Returns the number of probes and positions for `items` values and a rate of false
/// positives.
///
/// # Panics
///
/// Panics if `rate` is not between 0 and 1, both exclusive, or if the number of positions
/// does not fit in `usize`.
#[track_caller]
fn plan(items: usize, rate: f64) -> (u32, usize) {
    assert!(
        rate > 0.0 && rate < 1.0,
        "the rate of false positives must be between 0 and 1"
    );
    let probes = probes_for(rate);
    let len = bits_for(items, probes).expect("the filter is too large");

    (probes, len)
}

/// Returns the positions below `len` that belong to a value. They can repeat.
fn positions<T: Hash + ?Sized, S: BuildHasher>(
    hasher: &S,
    probes: u32,
    len: usize,
    value: &T,
) -> impl Iterator<Item = usize> + use<T, S> {
    // Double hashing: an arithmetic sequence is as good here as independent hashes. The odd
    // step keeps the positions apart.
    let start = mix(hasher.hash_one(value));
    let step = mix(start) | 1;

    (0..probes).map(move |probe| {
        let hash = start.wrapping_add(step.wrapping_mul(u64::from(probe)));

        scale(hash, len)
    })
}

/// Returns the smallest number of probes that reaches `rate` in a half full filter, where
/// each probe halves the rate.
fn probes_for(rate: f64) -> u32 {
    let mut probes = 1;
    let mut reached = 0.5;

    while reached > rate {
        reached /= 2.0;
        probes += 1;
    }

    probes
}

/// Returns the number of bits that is half full after `items` values, or `None` if it does
/// not fit in `usize`.
///
/// That is `items * probes / ln(2)`. The fraction 189/131 is slightly more than `1 / ln(2)`.
fn bits_for(items: usize, probes: u32) -> Option<usize> {
    let set = u128::try_from(items.max(1)).ok()? * u128::from(probes);

    usize::try_from((set * 189).div_ceil(131)).ok()
}

/// Spreads the entropy of a hash over all 64 bits, for hash functions with weak high bits.
///
/// This is the finalizer of `SplitMix64`.
const fn mix(hash: u64) -> u64 {
    let hash = hash.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let hash = (hash ^ (hash >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let hash = (hash ^ (hash >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);

    hash ^ (hash >> 31)
}

/// Maps a hash to `0..len` without a division.
fn scale(hash: u64, len: usize) -> usize {
    let len = u128::try_from(len).expect("usize has at most 128 bits");

    usize::try_from((u128::from(hash) * len) >> 64).expect("the result is less than len")
}
