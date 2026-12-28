//! Storage for the members of one chunk.

use alloc::vec::Vec;

use super::WordView;
use super::run::{self, Run};
use crate::boxed::BitBox;
use crate::effects::BitOpsMut;
use crate::iter::Ones;
use crate::ops::BitOps;
use crate::source::BitSource;

/// Number of integers in one chunk.
pub(crate) const CHUNK_BITS: usize = 1 << 16;

/// Largest number of members stored as an array. A bitmap is as large as an array of this
/// size.
pub(crate) const ARRAY_MAX: usize = 4096;

/// A set of 16-bit integers.
#[derive(Clone, Debug)]
pub(crate) enum Container {
    /// At most [`ARRAY_MAX`] members, strictly ascending.
    Array(Vec<u16>),
    /// More than [`ARRAY_MAX`] members.
    Bitmap {
        /// One bit per integer; the capacity is [`CHUNK_BITS`].
        bits: BitBox,
        /// Number of ones in `bits`.
        count: usize,
    },
    /// Ascending runs with gaps between them.
    Runs(Vec<Run>),
}

/// Iterator over the members of a [`Container`] in ascending order.
#[derive(Clone)]
pub(super) enum Members<'a> {
    /// Members of an array.
    Array(core::slice::Iter<'a, u16>),
    /// Ones of a bitmap.
    Bitmap(Ones<&'a BitBox>),
    /// Rest of the current run, as an inclusive range, and the following runs.
    Runs(core::ops::RangeInclusive<u16>, core::slice::Iter<'a, Run>),
}

/// Converts a position in a chunk, which is below [`CHUNK_BITS`], to `u16`.
#[expect(clippy::cast_possible_truncation, reason = "positions in a chunk fit")]
#[inline]
fn low(position: usize) -> u16 {
    debug_assert!(position < CHUNK_BITS);

    position as u16
}

impl Iterator for Members<'_> {
    type Item = u16;

    #[inline]
    fn next(&mut self) -> Option<u16> {
        match self {
            Self::Array(members) => members.next().copied(),
            Self::Bitmap(ones) => ones.next().map(low),
            Self::Runs(current, rest) => loop {
                if let Some(member) = current.next() {
                    return Some(member);
                }

                let run = rest.next()?;
                *current = run.first..=run.last;
            },
        }
    }
}

impl Container {
    /// Stores the ones of up to [`CHUNK_BITS`] dense bits; `None` if there are none.
    pub(super) fn from_bits(chunk: WordView<'_>) -> Option<Self> {
        let count = chunk.count_ones();

        if count <= ARRAY_MAX {
            return Self::from_members(chunk.iter_ones().map(low).collect());
        }

        let mut bits = BitBox::empty(CHUNK_BITS);
        bits.slice_mut(..chunk.len()).assign(chunk);

        Some(Self::Bitmap { bits, count })
    }

    /// Stores at most [`ARRAY_MAX`] ascending members; `None` if there are none.
    fn from_members(members: Vec<u16>) -> Option<Self> {
        debug_assert!(members.len() <= ARRAY_MAX);

        (!members.is_empty()).then_some(Self::Array(members))
    }

    /// Copies the members to a bitmap.
    pub(super) fn to_bits(&self) -> BitBox {
        match self {
            Self::Array(members) => BitBox::from_members(
                CHUNK_BITS,
                members.iter().map(|&member| usize::from(member)),
            ),
            Self::Bitmap { bits, .. } => bits.clone(),
            Self::Runs(runs) => {
                let mut bits = BitBox::empty(CHUNK_BITS);

                for run in runs {
                    bits.slice_mut(usize::from(run.first)..=usize::from(run.last))
                        .fill(true);
                }

                bits
            }
        }
    }

    /// Converts runs to an array or a bitmap so that single members can be changed.
    fn make_editable(&mut self) {
        if let Self::Runs(_) = self
            && let Some(members) = Self::from_bits(self.to_bits().slice(..))
        {
            *self = members;
        }
    }

    /// Returns the number of members.
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Array(members) => members.len(),
            Self::Bitmap { count, .. } => *count,
            Self::Runs(runs) => runs.iter().map(|run| run.len()).sum(),
        }
    }

    /// Returns the size of the storage in bytes.
    pub(super) fn memory(&self) -> usize {
        match self {
            Self::Array(members) => size_of_val(members.as_slice()),
            Self::Bitmap { .. } => CHUNK_BITS / 8,
            Self::Runs(runs) => size_of_val(runs.as_slice()),
        }
    }

    /// Iterates over the members in ascending order.
    #[expect(
        clippy::reversed_empty_ranges,
        reason = "an empty range makes the first step load the first run"
    )]
    pub(super) fn iter(&self) -> Members<'_> {
        match self {
            Self::Array(members) => Members::Array(members.iter()),
            Self::Bitmap { bits, .. } => Members::Bitmap(Ones::new(bits)),
            Self::Runs(runs) => Members::Runs(1..=0, runs.iter()),
        }
    }

    /// Tests whether `value` is a member.
    pub(super) fn contains(&self, value: u16) -> bool {
        match self {
            Self::Array(members) => members.binary_search(&value).is_ok(),
            Self::Bitmap { bits, .. } => bits.contains(value.into()),
            Self::Runs(runs) => run::contains(runs, value),
        }
    }

    /// Adds `value` and returns whether it was missing before.
    pub(super) fn insert(&mut self, value: u16) -> bool {
        if self.contains(value) {
            return false;
        }

        self.make_editable();

        if self.len() == ARRAY_MAX {
            *self = Self::Bitmap {
                bits: self.to_bits(),
                count: ARRAY_MAX,
            };
        }

        match self {
            Self::Array(members) => {
                let index = members.partition_point(|&member| member < value);
                members.insert(index, value);
            }
            Self::Bitmap { bits, count } => {
                bits.insert(value.into());
                *count += 1;
            }
            Self::Runs(_) => unreachable!("runs were converted above"),
        }

        true
    }

    /// Removes `value` and returns whether it was a member before. May leave no members.
    pub(super) fn remove(&mut self, value: u16) -> bool {
        if !self.contains(value) {
            return false;
        }

        self.make_editable();

        match self {
            Self::Array(members) => {
                let index = members.partition_point(|&member| member < value);
                members.remove(index);
            }
            Self::Bitmap { bits, count } => {
                bits.remove(value.into());
                *count -= 1;

                if *count == ARRAY_MAX {
                    *self = Self::Array(self.iter().collect());
                }
            }
            Self::Runs(_) => unreachable!("runs were converted above"),
        }

        true
    }

    /// Switches to the smallest form.
    pub(super) fn optimize(&mut self) {
        let runs = run::collect(self.iter());
        self.make_editable();

        if size_of_val(runs.as_slice()) < self.memory() {
            *self = Self::Runs(runs);
        }
    }

    /// Counts the members below `value`.
    pub(super) fn rank(&self, value: u16) -> usize {
        match self {
            Self::Array(members) => members.partition_point(|&member| member < value),
            Self::Bitmap { bits, .. } => bits.rank1(value.into()),
            Self::Runs(runs) => run::rank(runs, value),
        }
    }

    /// Finds the member that has `rank` members below it.
    pub(super) fn select(&self, rank: usize) -> Option<u16> {
        match self {
            Self::Array(members) => members.get(rank).copied(),
            Self::Bitmap { bits, .. } => bits.select1(rank).map(low),
            Self::Runs(runs) => run::select(runs, rank),
        }
    }

    /// Returns the members for which `keep` holds. The container must be an array.
    fn filtered(members: &[u16], keep: impl Fn(u16) -> bool) -> Option<Self> {
        Self::from_members(
            members
                .iter()
                .copied()
                .filter(|&member| keep(member))
                .collect(),
        )
    }

    /// Evaluates a lazy expression over two bitmaps.
    fn evaluate<S: BitSource>(expression: S) -> Option<Self> {
        Self::from_bits(BitBox::from_source(expression).slice(..))
    }

    /// Orders two containers so that an array, the smaller one if there are two, is first.
    fn array_first<'a>(&'a self, other: &'a Self) -> (&'a Self, &'a Self) {
        match (self, other) {
            (Self::Array(left), Self::Array(right)) if right.len() < left.len() => (other, self),
            (Self::Array(_), _) => (self, other),
            _ => (other, self),
        }
    }

    /// Returns the members of both containers together.
    pub(super) fn union(&self, other: &Self) -> Option<Self> {
        if self.len() + other.len() <= ARRAY_MAX {
            let mut members: Vec<u16> = self.iter().chain(other.iter()).collect();
            members.sort_unstable();
            members.dedup();

            return Self::from_members(members);
        }

        Self::evaluate(&self.to_bits() | &other.to_bits())
    }

    /// Returns the common members.
    pub(super) fn intersection(&self, other: &Self) -> Option<Self> {
        match self.array_first(other) {
            (Self::Array(members), other) => {
                Self::filtered(members, |member| other.contains(member))
            }
            _ => Self::evaluate(&self.to_bits() & &other.to_bits()),
        }
    }

    /// Returns the members that are not in `other`.
    pub(super) fn difference(&self, other: &Self) -> Option<Self> {
        match self {
            Self::Array(members) => Self::filtered(members, |member| !other.contains(member)),
            _ => Self::evaluate(&self.to_bits() & !&other.to_bits()),
        }
    }

    /// Returns the members that are in exactly one of the containers.
    pub(super) fn symmetric_difference(&self, other: &Self) -> Option<Self> {
        if self.len() + other.len() <= ARRAY_MAX {
            let left = self.iter().filter(|&member| !other.contains(member));
            let right = other.iter().filter(|&member| !self.contains(member));
            let mut members: Vec<u16> = left.chain(right).collect();
            members.sort_unstable();

            return Self::from_members(members);
        }

        Self::evaluate(&self.to_bits() ^ &other.to_bits())
    }

    /// Counts the common members.
    pub(super) fn intersection_count(&self, other: &Self) -> usize {
        match self.array_first(other) {
            (Self::Array(members), other) => members
                .iter()
                .filter(|&&member| other.contains(member))
                .count(),
            (Self::Bitmap { bits: left, .. }, Self::Bitmap { bits: right, .. }) => {
                left.intersection_count(right)
            }
            (Self::Runs(runs), Self::Bitmap { bits, .. })
            | (Self::Bitmap { bits, .. }, Self::Runs(runs)) => runs
                .iter()
                .map(|run| {
                    bits.slice(usize::from(run.first)..=usize::from(run.last))
                        .count_ones()
                })
                .sum(),
            (left, right) => left.to_bits().intersection_count(right.to_bits()),
        }
    }
}
