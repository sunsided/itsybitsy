//! Applies random edits to a `BitVec` and compares it with a `Vec<bool>`.
#![no_main]

use itsybitsy::{BitVec, prelude::*};
use libfuzzer_sys::arbitrary::{self, Arbitrary};
use libfuzzer_sys::fuzz_target;

/// Longest vector that `Resize` creates.
const MAX_LEN: usize = 1500;

/// One change of the vector. Positions are reduced to the valid range.
#[derive(Arbitrary, Debug)]
enum Edit {
    /// Appends a bit.
    Push(bool),
    /// Removes the last bit.
    Pop,
    /// Inserts a bit in the middle.
    Insert(u16, bool),
    /// Removes a bit and keeps the order.
    Remove(u16),
    /// Removes a bit and fills the gap with the last one.
    SwapRemove(u16),
    /// Writes a bit that can be behind the end.
    GrowAndSet(u16, bool),
    /// Changes the length.
    Resize(u16, bool),
    /// Writes a range.
    Fill(u16, u16, bool),
    /// Reverses a range.
    Reverse(u16, u16),
    /// Moves the end of the vector to its front.
    SplitAndSwap(u16),
}

/// Reduces a position to `0..=max`.
fn limit(position: u16, max: usize) -> usize {
    usize::from(position) % (max + 1)
}

/// Turns two positions into a valid range.
fn range(a: u16, b: u16, len: usize) -> std::ops::Range<usize> {
    let (a, b) = (limit(a, len), limit(b, len));

    a.min(b)..a.max(b)
}

/// Applies an edit to both vectors.
fn apply(edit: &Edit, bits: &mut BitVec, expected: &mut Vec<bool>) {
    let len = expected.len();

    match *edit {
        Edit::Push(bit) => {
            bits.push(bit);
            expected.push(bit);
        }
        Edit::Pop => assert_eq!(bits.pop(), expected.pop()),
        Edit::Insert(index, bit) => {
            bits.insert(limit(index, len), bit);
            expected.insert(limit(index, len), bit);
        }
        Edit::Remove(index) if len > 0 => {
            let index = limit(index, len - 1);
            assert_eq!(bits.remove(index), expected.remove(index));
        }
        Edit::SwapRemove(index) if len > 0 => {
            let index = limit(index, len - 1);
            assert_eq!(bits.swap_remove(index), expected.swap_remove(index));
        }
        Edit::Remove(_) | Edit::SwapRemove(_) => {}
        Edit::GrowAndSet(index, bit) => {
            let index = limit(index, MAX_LEN);
            bits.grow_and_set(index, bit);
            expected.resize(len.max(index + 1), false);
            expected[index] = bit;
        }
        Edit::Resize(new, bit) => {
            bits.resize(limit(new, MAX_LEN), bit);
            expected.resize(limit(new, MAX_LEN), bit);
        }
        Edit::Fill(a, b, bit) => {
            bits.slice_mut(range(a, b, len)).fill(bit);
            expected[range(a, b, len)].fill(bit);
        }
        Edit::Reverse(a, b) => {
            bits.slice_mut(range(a, b, len)).reverse();
            expected[range(a, b, len)].reverse();
        }
        Edit::SplitAndSwap(at) => {
            let mut tail = bits.split_off(limit(at, len));
            tail.extend_from_source(&*bits);
            *bits = tail;
            expected.rotate_left(limit(at, len));
        }
    }
}

fuzz_target!(|edits: Vec<Edit>| {
    let mut bits = BitVec::new();
    let mut expected = Vec::new();

    for edit in &edits {
        apply(edit, &mut bits, &mut expected);
        assert_eq!(bits.len(), expected.len());
    }

    assert!(bits.iter_bits().eq(expected.iter().copied()));
    // Equality compares words, so this also finds stray bits behind the end.
    assert_eq!(bits, expected.into_iter().collect::<BitVec>());
});
