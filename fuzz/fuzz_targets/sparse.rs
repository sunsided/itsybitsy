//! Applies random edits to a `SparseBitSet` and compares it with a `BTreeSet`.
//!
//! The edits stay in two chunks and include long runs, so that the containers often change
//! their form.
#![no_main]

use std::collections::BTreeSet;

use itsybitsy::SparseBitSet;
use libfuzzer_sys::arbitrary::{self, Arbitrary};
use libfuzzer_sys::fuzz_target;

/// A value in the first or the last chunk.
#[derive(Arbitrary, Clone, Copy, Debug)]
struct Value {
    /// Selects the last chunk.
    last_chunk: bool,
    /// The position in the chunk.
    low: u16,
}

impl Value {
    /// Returns the value `offset` positions further in the same chunk, with wrap-around.
    fn at(self, offset: u16) -> u32 {
        let base = if self.last_chunk { 0xFFFF_0000 } else { 0 };

        base + u32::from(self.low.wrapping_add(offset))
    }
}

/// One change of the set.
#[derive(Arbitrary, Debug)]
enum Edit {
    /// Adds one value.
    Insert(Value),
    /// Removes one value.
    Remove(Value),
    /// Adds many adjacent values.
    InsertRun(Value, u16),
    /// Removes many adjacent values.
    RemoveRun(Value, u16),
    /// Lets the set choose the smallest containers.
    Optimize,
    /// Keeps the current members as the second operand of the set operations.
    Remember,
}

/// The set under test with its reference.
#[derive(Clone, Default)]
struct Pair {
    /// The set under test.
    set: SparseBitSet,
    /// What it must contain.
    expected: BTreeSet<u32>,
}

impl Pair {
    /// Adds a value to both.
    fn insert(&mut self, value: u32) {
        assert_eq!(self.set.insert(value), self.expected.insert(value));
    }

    /// Removes a value from both.
    fn remove(&mut self, value: u32) {
        assert_eq!(self.set.remove(value), self.expected.remove(&value));
    }

    /// Compares the members, the count and the encoding.
    fn check(&self) {
        assert_eq!(self.set.len(), self.expected.len() as u64);
        assert!(self.set.iter().eq(self.expected.iter().copied()));
        assert_eq!(
            SparseBitSet::from_bytes(&self.set.to_bytes()).as_ref(),
            Ok(&self.set)
        );
    }

    /// Compares the operations on two sets.
    fn check_operations(&self, other: &Self) {
        let (a, b) = (&self.expected, &other.expected);
        assert!(self.set.union(&other.set).iter().eq(a.union(b).copied()));
        assert!(
            self.set
                .intersection(&other.set)
                .iter()
                .eq(a.intersection(b).copied())
        );
        assert!(
            self.set
                .difference(&other.set)
                .iter()
                .eq(a.difference(b).copied())
        );
        assert!(
            self.set
                .symmetric_difference(&other.set)
                .iter()
                .eq(a.symmetric_difference(b).copied())
        );
        assert_eq!(self.set.is_subset_of(&other.set), a.is_subset(b));
    }
}

fuzz_target!(|edits: Vec<Edit>| {
    let mut current = Pair::default();
    let mut remembered = Pair::default();

    // Runs are expensive in the reference, so the number of edits is limited.
    for edit in edits.into_iter().take(24) {
        match edit {
            Edit::Insert(value) => current.insert(value.at(0)),
            Edit::Remove(value) => current.remove(value.at(0)),
            Edit::InsertRun(start, len) => {
                (0..len % 6000).for_each(|offset| current.insert(start.at(offset)));
            }
            Edit::RemoveRun(start, len) => {
                (0..len % 6000).for_each(|offset| current.remove(start.at(offset)));
            }
            Edit::Optimize => current.set.optimize(),
            Edit::Remember => remembered = current.clone(),
        }
    }

    current.check();
    current.check_operations(&remembered);
    remembered.check_operations(&current);
});
