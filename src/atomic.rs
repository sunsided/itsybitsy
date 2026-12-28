//! Bit sets that several threads or interrupt handlers can share.

use core::sync::atomic::{AtomicU32, Ordering};

use crate::set::BitSet;
#[cfg(target_has_atomic = "32")]
use crate::word::check_index;
use crate::word::{WORD_BITS, Word, bit_mask, words_for};

/// Maps [`Word`] to its atomic counterpart.
trait Atomic {
    /// The atomic integer with the same size.
    type Cell;
}

impl Atomic for u32 {
    type Cell = AtomicU32;
}

#[cfg(target_has_atomic = "64")]
impl Atomic for u64 {
    type Cell = core::sync::atomic::AtomicU64;
}

/// The atomic integer that stores one [`Word`].
type AtomicWord = <Word as Atomic>::Cell;

/// A set of the integers `0..BITS` that can be changed through a shared reference.
///
/// Write the type as `AtomicBitSet![128]`. Each operation is atomic for one word; there is
/// no atomic view of the entire set. The [`Ordering`] arguments mean what they mean for the
/// standard atomic integers.
///
/// On targets without compare-and-swap, such as Cortex-M0, only [`contains`](Self::contains),
/// [`load`](Self::load) and [`store`](Self::store) exist.
///
/// ```
/// use core::sync::atomic::Ordering::Relaxed;
/// use itsybitsy::AtomicBitSet;
///
/// static CLAIMED: AtomicBitSet![64] = <AtomicBitSet![64]>::new();
///
/// assert!(CLAIMED.insert(3, Relaxed));
/// assert!(!CLAIMED.insert(3, Relaxed));
/// assert!(CLAIMED.load(Relaxed).contains(3));
/// ```
#[derive(Debug)]
#[repr(transparent)]
pub struct AtomicBitSet<const BITS: usize, const WORDS: usize> {
    /// Bit `i` is in word `i / WORD_BITS`. Bits from `BITS` on are always zero.
    words: [AtomicWord; WORDS],
}

/// Names the [`AtomicBitSet`](struct@crate::AtomicBitSet) type for a number of bits.
#[macro_export]
macro_rules! AtomicBitSet {
    ($bits:expr) => {
        $crate::AtomicBitSet<{ $bits }, { $crate::words_for($bits) }>
    };
}

impl<const BITS: usize, const WORDS: usize> AtomicBitSet<BITS, WORDS> {
    /// Creates an empty set, also in a `static`.
    #[must_use]
    #[inline]
    pub const fn new() -> Self {
        const {
            assert!(
                WORDS == words_for(BITS),
                "write the type as AtomicBitSet![BITS] to get the right number of words"
            );
        }

        Self {
            words: [const { AtomicWord::new(0) }; WORDS],
        }
    }

    /// Tests whether `index` is a member. Integers from `BITS` on never are.
    #[must_use]
    #[inline]
    pub fn contains(&self, index: usize, order: Ordering) -> bool {
        index < BITS && self.words[index / WORD_BITS].load(order) & bit_mask(index) != 0
    }

    /// Copies the set, one atomic word at a time.
    #[must_use]
    #[inline]
    pub fn load(&self, order: Ordering) -> BitSet<BITS, WORDS> {
        BitSet::from_words(core::array::from_fn(|index| self.words[index].load(order)))
    }

    /// Overwrites the set, one atomic word at a time.
    #[inline]
    pub fn store(&self, set: &BitSet<BITS, WORDS>, order: Ordering) {
        for (target, &word) in self.words.iter().zip(set.as_words()) {
            target.store(word, order);
        }
    }

    /// Takes the set out of its atomics.
    #[must_use]
    #[inline]
    pub fn into_inner(self) -> BitSet<BITS, WORDS> {
        BitSet::from_words(self.words.map(AtomicWord::into_inner))
    }
}

/// Read-modify-write operations, which need compare-and-swap or an equivalent.
#[cfg(target_has_atomic = "32")]
impl<const BITS: usize, const WORDS: usize> AtomicBitSet<BITS, WORDS> {
    /// Adds `index` and returns whether this call was the one that added it.
    ///
    /// # Panics
    ///
    /// Panics if `index` is not below `BITS`.
    #[inline]
    #[track_caller]
    pub fn insert(&self, index: usize, order: Ordering) -> bool {
        check_index(index, BITS);

        self.words[index / WORD_BITS].fetch_or(bit_mask(index), order) & bit_mask(index) == 0
    }

    /// Removes `index` and returns whether this call was the one that removed it.
    ///
    /// # Panics
    ///
    /// Panics if `index` is not below `BITS`.
    #[inline]
    #[track_caller]
    pub fn remove(&self, index: usize, order: Ordering) -> bool {
        check_index(index, BITS);

        self.words[index / WORD_BITS].fetch_and(!bit_mask(index), order) & bit_mask(index) != 0
    }

    /// Adds `index` if it is missing, removes it otherwise, and returns the new membership.
    ///
    /// # Panics
    ///
    /// Panics if `index` is not below `BITS`.
    #[inline]
    #[track_caller]
    pub fn toggle(&self, index: usize, order: Ordering) -> bool {
        check_index(index, BITS);

        self.words[index / WORD_BITS].fetch_xor(bit_mask(index), order) & bit_mask(index) == 0
    }
}

impl<const BITS: usize, const WORDS: usize> Default for AtomicBitSet<BITS, WORDS> {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl<const BITS: usize, const WORDS: usize> From<BitSet<BITS, WORDS>>
    for AtomicBitSet<BITS, WORDS>
{
    #[inline]
    fn from(set: BitSet<BITS, WORDS>) -> Self {
        Self {
            words: set.as_words().map(AtomicWord::new),
        }
    }
}
