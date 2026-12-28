//! Compressed sets of 32-bit integers.

mod container;
mod run;

use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

pub(crate) use container::{ARRAY_MAX, CHUNK_BITS, Container};
pub(crate) use run::Run;

use crate::ops::BitOps;
use crate::source::BitSource;
use crate::vec::BitVec;
use crate::view::View;
use crate::word::{WORD_BITS, Word};

/// A set of `u32` integers that adapts its storage to their distribution.
///
/// The integers are grouped into chunks of 65536. Each chunk is stored in the form that
/// suits it, as in the Roaring bitmap scheme:
///
/// | Form | Used for | Size |
/// |---|---|---|
/// | sorted array | up to 4096 members | 2 bytes per member |
/// | bitmap | more members | 8 KiB |
/// | runs | chunks where [`optimize`](Self::optimize) finds it smallest | 4 bytes per run |
///
/// Arrays and bitmaps replace each other automatically. Changing a chunk stored as runs
/// converts it back to one of them.
///
/// Queries that name a member take time logarithmic in the number of chunks and in the size
/// of one array or run list. Set operations are linear in the sizes of the chunks that
/// exist in both sets.
///
/// ```
/// use itsybitsy::SparseBitSet;
///
/// let evens: SparseBitSet = (0..1_000_000).step_by(2).collect();
/// let large: SparseBitSet = [5, 999_998, 4_000_000_000].into_iter().collect();
///
/// assert_eq!(evens.intersection_count(&large), 1);
/// assert_eq!(evens.union(&large).len(), 500_002);
/// assert_eq!(large.select(2), Some(4_000_000_000));
/// ```
#[derive(Clone, Default)]
pub struct SparseBitSet {
    /// Chunks in ascending key order. No chunk is empty.
    chunks: Vec<Chunk>,
}

/// The members that share their upper 16 bits.
#[derive(Clone)]
pub(crate) struct Chunk {
    /// The upper 16 bits.
    pub(crate) key: u16,
    /// The lower 16 bits of all members.
    pub(crate) members: Container,
}

/// Splits an integer into the chunk key and the position inside the chunk.
#[inline]
const fn split(value: u32) -> (u16, u16) {
    let [a, b, c, d] = value.to_be_bytes();

    (u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d]))
}

/// Joins a chunk key and a position inside the chunk.
#[inline]
fn join(key: u16, low: u16) -> u32 {
    u32::from(key) << 16 | u32::from(low)
}

/// Which chunks a set operation keeps when only one of the sets has them.
#[derive(Clone, Copy)]
struct Keep {
    /// Keep chunks that only the left set has.
    left: bool,
    /// Keep chunks that only the right set has.
    right: bool,
}

impl SparseBitSet {
    /// Creates an empty set without allocating.
    #[must_use]
    #[inline]
    pub const fn new() -> Self {
        Self { chunks: Vec::new() }
    }

    /// Creates a set from chunks that satisfy the invariants of the type.
    pub(crate) const fn from_chunks(chunks: Vec<Chunk>) -> Self {
        Self { chunks }
    }

    /// Returns the chunks in ascending key order.
    pub(crate) fn chunks(&self) -> &[Chunk] {
        &self.chunks
    }

    /// Collects the positions of the ones in a dense sequence.
    ///
    /// # Panics
    ///
    /// Panics if a position does not fit in `u32`.
    #[must_use]
    #[track_caller]
    pub fn from_source<S: BitSource>(source: S) -> Self {
        let bits = BitVec::from_source(source);
        let mut chunks = Vec::new();

        for (index, chunk) in bits.slice(..).chunks(CHUNK_BITS).enumerate() {
            if let Some(members) = Container::from_bits(chunk) {
                let key = u16::try_from(index).expect("positions fit in u32");
                chunks.push(Chunk { key, members });
            }
        }

        Self { chunks }
    }

    /// Converts the set to a dense sequence of `len` bits.
    ///
    /// # Panics
    ///
    /// Panics if a member is not below `len`.
    #[must_use]
    #[track_caller]
    pub fn to_bitvec(&self, len: usize) -> BitVec {
        let mut bits = BitVec::zeros(len);

        for chunk in &self.chunks {
            let start = usize::from(chunk.key) * CHUNK_BITS;

            if let Container::Array(members) = &chunk.members {
                for &member in members {
                    bits.set(start + usize::from(member), true);
                }

                continue;
            }

            let width = len.saturating_sub(start).min(CHUNK_BITS);
            let members = chunk.members.to_bits();
            let (inside, outside) = members.slice(..).split_at(width);
            assert!(outside.none(), "bit index out of range");
            bits.slice_mut(start..start + width).copy_from(inside);
        }

        bits
    }

    /// Returns the index of the chunk with `key`, or where to insert it.
    #[inline]
    fn find(&self, key: u16) -> Result<usize, usize> {
        self.chunks.binary_search_by_key(&key, |chunk| chunk.key)
    }

    /// Returns the number of members. Linear in the number of chunks.
    #[must_use]
    pub fn len(&self) -> u64 {
        self.chunks
            .iter()
            .map(|chunk| chunk.members.len() as u64)
            .sum()
    }

    /// Tests whether the set has no members. Constant time.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// Tests whether `value` is a member.
    #[must_use]
    pub fn contains(&self, value: u32) -> bool {
        let (key, low) = split(value);

        self.find(key)
            .is_ok_and(|index| self.chunks[index].members.contains(low))
    }

    /// Adds `value` and returns whether it was missing before.
    ///
    /// May move up to 4096 members of the chunk, or all chunks if a new one is needed.
    pub fn insert(&mut self, value: u32) -> bool {
        let (key, low) = split(value);

        match self.find(key) {
            Ok(index) => self.chunks[index].members.insert(low),
            Err(index) => {
                let members = Container::Array(alloc::vec![low]);
                self.chunks.insert(index, Chunk { key, members });

                true
            }
        }
    }

    /// Removes `value` and returns whether it was a member before.
    pub fn remove(&mut self, value: u32) -> bool {
        let (key, low) = split(value);
        let Ok(index) = self.find(key) else {
            return false;
        };
        let removed = self.chunks[index].members.remove(low);

        if self.chunks[index].members.len() == 0 {
            self.chunks.remove(index);
        }

        removed
    }

    /// Removes all members.
    pub fn clear(&mut self) {
        self.chunks.clear();
    }

    /// Stores each chunk in its smallest form, runs included.
    ///
    /// Worthwhile after building a set with long runs that will mostly be read.
    pub fn optimize(&mut self) {
        for chunk in &mut self.chunks {
            chunk.members.optimize();
        }
    }

    /// Returns the approximate heap memory used by the members, in bytes.
    #[must_use]
    pub fn memory(&self) -> usize {
        self.chunks.iter().map(|chunk| chunk.members.memory()).sum()
    }

    /// Iterates over the members in ascending order.
    pub fn iter(&self) -> Iter<'_> {
        Iter {
            chunks: self.chunks.iter(),
            current: None,
        }
    }

    /// Returns the smallest member. Constant time, or linear in the words of one bitmap.
    #[must_use]
    pub fn first(&self) -> Option<u32> {
        self.select(0)
    }

    /// Counts the members below `value`.
    ///
    /// Linear in the number of chunks, plus one chunk.
    #[must_use]
    pub fn rank(&self, value: u32) -> u64 {
        let (key, low) = split(value);
        let mut rank = 0;

        for chunk in &self.chunks {
            match chunk.key.cmp(&key) {
                Ordering::Less => rank += chunk.members.len() as u64,
                Ordering::Equal => return rank + chunk.members.rank(low) as u64,
                Ordering::Greater => break,
            }
        }

        rank
    }

    /// Finds the member that has `rank` members below it.
    ///
    /// Linear in the number of chunks, plus one chunk.
    #[must_use]
    pub fn select(&self, rank: u64) -> Option<u32> {
        let mut rank = rank;

        for chunk in &self.chunks {
            let len = chunk.members.len() as u64;

            if rank < len {
                let low = chunk.members.select(usize::try_from(rank).ok()?)?;

                return Some(join(chunk.key, low));
            }

            rank -= len;
        }

        None
    }

    /// Iterates over the chunks that exist in both sets.
    fn common<'a>(
        &'a self,
        other: &'a Self,
    ) -> impl Iterator<Item = (&'a Container, &'a Container)> {
        let mut rest = other.chunks.as_slice();

        self.chunks.iter().filter_map(move |chunk| {
            let skip = rest.partition_point(|candidate| candidate.key < chunk.key);
            rest = &rest[skip..];
            let candidate = rest.first()?;

            (candidate.key == chunk.key).then_some((&chunk.members, &candidate.members))
        })
    }

    /// Merges two sets chunk by chunk; `both` combines chunks that exist in both.
    fn merge(
        &self,
        other: &Self,
        keep: Keep,
        both: impl Fn(&Container, &Container) -> Option<Container>,
    ) -> Self {
        let mut chunks = Vec::new();
        let (mut left, mut right) = (
            self.chunks.iter().peekable(),
            other.chunks.iter().peekable(),
        );

        loop {
            let order = match (left.peek(), right.peek()) {
                (Some(left), Some(right)) => left.key.cmp(&right.key),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => break,
            };

            match order {
                Ordering::Less => chunks.extend(left.next().filter(|_| keep.left).cloned()),
                Ordering::Greater => chunks.extend(right.next().filter(|_| keep.right).cloned()),
                Ordering::Equal => {
                    let pair = left.next().zip(right.next());
                    chunks.extend(pair.and_then(|(left, right)| {
                        both(&left.members, &right.members).map(|members| Chunk {
                            key: left.key,
                            members,
                        })
                    }));
                }
            }
        }

        Self { chunks }
    }

    /// Returns the integers that are in at least one of the sets.
    #[must_use]
    pub fn union(&self, other: &Self) -> Self {
        let keep = Keep {
            left: true,
            right: true,
        };

        self.merge(other, keep, Container::union)
    }

    /// Returns the integers that are in both sets.
    #[must_use]
    pub fn intersection(&self, other: &Self) -> Self {
        let keep = Keep {
            left: false,
            right: false,
        };

        self.merge(other, keep, Container::intersection)
    }

    /// Returns the members of this set that are not in `other`.
    #[must_use]
    pub fn difference(&self, other: &Self) -> Self {
        let keep = Keep {
            left: true,
            right: false,
        };

        self.merge(other, keep, Container::difference)
    }

    /// Returns the integers that are in exactly one of the sets.
    #[must_use]
    pub fn symmetric_difference(&self, other: &Self) -> Self {
        let keep = Keep {
            left: true,
            right: true,
        };

        self.merge(other, keep, Container::symmetric_difference)
    }

    /// Counts the integers that are in both sets, without building their intersection.
    #[must_use]
    pub fn intersection_count(&self, other: &Self) -> u64 {
        self.common(other)
            .map(|(left, right)| left.intersection_count(right) as u64)
            .sum()
    }

    /// Counts the integers that are in exactly one of the sets.
    #[must_use]
    pub fn hamming_distance(&self, other: &Self) -> u64 {
        self.len() + other.len() - 2 * self.intersection_count(other)
    }

    /// Tests whether the sets have a common member.
    #[must_use]
    pub fn intersects(&self, other: &Self) -> bool {
        self.common(other)
            .any(|(left, right)| left.intersection_count(right) > 0)
    }

    /// Tests whether the sets have no common member.
    #[must_use]
    pub fn is_disjoint(&self, other: &Self) -> bool {
        !self.intersects(other)
    }

    /// Tests whether all members are also in `other`.
    #[must_use]
    pub fn is_subset_of(&self, other: &Self) -> bool {
        self.intersection_count(other) == self.len()
    }
}

/// Iterator over the members of a [`SparseBitSet`]. Created by [`SparseBitSet::iter`].
#[derive(Clone)]
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct Iter<'a> {
    /// The chunks not started yet.
    chunks: core::slice::Iter<'a, Chunk>,
    /// Key and remaining members of the current chunk.
    current: Option<(u16, container::Members<'a>)>,
}

impl Iterator for Iter<'_> {
    type Item = u32;

    #[inline]
    fn next(&mut self) -> Option<u32> {
        loop {
            if let Some((key, members)) = &mut self.current
                && let Some(low) = members.next()
            {
                return Some(join(*key, low));
            }

            let chunk = self.chunks.next()?;
            self.current = Some((chunk.key, chunk.members.iter()));
        }
    }
}

impl core::iter::FusedIterator for Iter<'_> {}

impl<'a> IntoIterator for &'a SparseBitSet {
    type Item = u32;
    type IntoIter = Iter<'a>;

    #[inline]
    fn into_iter(self) -> Iter<'a> {
        self.iter()
    }
}

impl Extend<u32> for SparseBitSet {
    fn extend<I: IntoIterator<Item = u32>>(&mut self, iter: I) {
        for value in iter {
            self.insert(value);
        }
    }
}

impl FromIterator<u32> for SparseBitSet {
    fn from_iter<I: IntoIterator<Item = u32>>(iter: I) -> Self {
        let mut set = Self::new();
        set.extend(iter);

        set
    }
}

impl PartialEq for SparseBitSet {
    /// Compares the members; how they are stored does not matter.
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().eq(other)
    }
}

impl Eq for SparseBitSet {}

impl fmt::Debug for SparseBitSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self).finish()
    }
}

/// A view of consecutive words, the shape in which chunks of dense bits arrive.
type WordView<'a> = View<&'a [Word]>;

// Chunks of a bit vector start at word boundaries only if this holds.
const _: () = assert!(CHUNK_BITS.is_multiple_of(WORD_BITS));
