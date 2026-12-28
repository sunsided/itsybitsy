//! Runs of consecutive members.

use alloc::vec::Vec;

/// Consecutive members `first..=last`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Run {
    /// The smallest member.
    pub(crate) first: u16,
    /// The largest member, not less than `first`.
    pub(crate) last: u16,
}

impl Run {
    /// Returns the number of members, at least 1.
    #[inline]
    pub(crate) fn len(self) -> usize {
        usize::from(self.last - self.first) + 1
    }
}

/// Groups ascending members into maximal runs.
pub(super) fn collect(members: impl Iterator<Item = u16>) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();

    for member in members {
        match runs.last_mut() {
            Some(run) if run.last.checked_add(1) == Some(member) => run.last = member,
            _ => runs.push(Run {
                first: member,
                last: member,
            }),
        }
    }

    runs
}

/// Tests whether one of the ascending `runs` has `value`.
pub(super) fn contains(runs: &[Run], value: u16) -> bool {
    let index = runs.partition_point(|run| run.last < value);

    runs.get(index).is_some_and(|run| run.first <= value)
}

/// Counts the members below `value`.
pub(super) fn rank(runs: &[Run], value: u16) -> usize {
    runs.iter()
        .take_while(|run| run.first < value)
        .map(|run| run.len().min(usize::from(value - run.first)))
        .sum()
}

/// Finds the member that has `rank` members below it.
pub(super) fn select(runs: &[Run], rank: usize) -> Option<u16> {
    let mut rank = rank;

    for run in runs {
        if rank < run.len() {
            return Some(run.first + u16::try_from(rank).ok()?);
        }

        rank -= run.len();
    }

    None
}
