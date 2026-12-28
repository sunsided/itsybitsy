//! Indexes for fast rank and select.
//!
//! *Rank* counts the ones before a position, *select* finds the position of the n-th one.
//! [`BitOps`](crate::BitOps) answers both by scanning. The indexes here precompute counts:
//!
//! | Strategy | Rank | Select | Memory, relative to the bits | Updates |
//! |---|---|---|---|---|
//! | [`BitOps::rank1`](crate::BitOps::rank1) | linear in words | linear in words | none | any |
//! | [`PrefixRank`] | constant, one word read | logarithmic | 100 % with 64-bit words | none |
//! | [`RankSelect`] | constant, at most 8 words read | logarithmic | about 3 % | none |
//! | [`FenwickRank`] | logarithmic | logarithmic | about 13 % | logarithmic |
//!
//! [`PrefixRank`] and [`RankSelect`] own their bits or borrow them, so the bits cannot
//! change underneath the index unless their type has interior mutability.
//!
//! ```
//! use itsybitsy::{bitvec, rank::RankSelect};
//!
//! let index = RankSelect::new(bitvec![1, 0, 1, 1, 0, 0, 1, 0]);
//!
//! assert_eq!(index.rank1(5), 3);
//! assert_eq!(index.select1(2), Some(3));
//! assert_eq!(index.select0(1), Some(4));
//! ```

mod fenwick;
mod hierarchical;
mod prefix;

pub use fenwick::FenwickRank;
pub use hierarchical::RankSelect;
pub use prefix::PrefixRank;

use crate::ops::narrow;
use crate::source::BitSource;
use crate::word::{WORD_BITS, Word, low_mask, select_in_word, word_mask};

/// Which bit value a select query looks for.
#[derive(Clone, Copy)]
struct Target(bool);

impl Target {
    /// Converts a number of ones among `bits` bits to the number of target bits.
    #[inline]
    fn count(self, ones: usize, bits: usize) -> usize {
        if self.0 { ones } else { bits - ones }
    }

    /// Returns word `index` with the target bits as ones and unused bits cleared.
    #[inline]
    fn word<B: BitSource>(self, bits: &B, index: usize) -> Word {
        let word = bits.word(index);

        (if self.0 { word } else { !word }) & word_mask(bits.bit_len(), index)
    }
}

/// Counts the ones of word `position / WORD_BITS` that are before `position`.
#[inline]
fn rank_in_word<B: BitSource>(bits: &B, position: usize) -> usize {
    let offset = position % WORD_BITS;

    if offset == 0 {
        0
    } else {
        (bits.word(position / WORD_BITS) & low_mask(offset)).count_ones() as usize
    }
}

/// Finds the `rank`-th target bit in word `index`; the word must have it.
#[inline]
fn position_in_word<B: BitSource>(bits: &B, index: usize, target: Target, rank: usize) -> usize {
    index * WORD_BITS + select_in_word(target.word(bits, index), narrow(rank))
}

/// Returns the last index in `0..len` whose `count` is at most `rank`.
///
/// `count` must not decrease, and `count(0)` must be zero.
#[inline]
fn last_at_most(len: usize, rank: usize, count: impl Fn(usize) -> usize) -> usize {
    let mut low = 0;
    let mut high = len;

    while high - low > 1 {
        let middle = low.midpoint(high);

        if count(middle) <= rank {
            low = middle;
        } else {
            high = middle;
        }
    }

    low
}

/// Panics unless `position` is a valid argument for a rank query.
#[inline]
#[track_caller]
fn check_position(position: usize, len: usize) {
    assert!(position <= len, "bit index out of range");
}
