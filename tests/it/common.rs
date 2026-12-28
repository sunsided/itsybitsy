//! Strategies and conversions shared by the tests.

use itsybitsy::{BLOCK_BITS, BitSource, BitVec, WORD_BITS, prelude::*};
use proptest::prelude::*;

/// Lengths that favour the edges of words and blocks, and sizes that trigger SIMD dispatch.
pub fn lengths() -> impl Strategy<Value = usize> {
    prop_oneof![
        0..=2 * WORD_BITS + 1,
        (1_usize..if cfg!(miri) { 2 } else { 5 }, 0_usize..3)
            .prop_map(|(blocks, offset)| blocks * BLOCK_BITS + offset - 1),
        0_usize..if cfg!(miri) { 200 } else { 2500 },
    ]
}

/// Random bits with a random density, all-zero and all-one runs included.
pub fn bools(len: usize) -> impl Strategy<Value = Vec<bool>> {
    prop_oneof![Just(0.0), Just(1.0), 0.0..=1.0]
        .prop_flat_map(move |density| prop::collection::vec(prop::bool::weighted(density), len))
}

/// One random sequence.
pub fn one() -> impl Strategy<Value = Vec<bool>> {
    lengths().prop_flat_map(bools)
}

/// Two random sequences of equal length.
pub fn two() -> impl Strategy<Value = (Vec<bool>, Vec<bool>)> {
    lengths().prop_flat_map(|len| (bools(len), bools(len)))
}

/// Three random sequences of equal length.
pub fn three() -> impl Strategy<Value = (Vec<bool>, Vec<bool>, Vec<bool>)> {
    lengths().prop_flat_map(|len| (bools(len), bools(len), bools(len)))
}

/// Converts reference bits to a [`BitVec`].
pub fn pack(bits: &[bool]) -> BitVec {
    bits.iter().copied().collect()
}

/// Converts any sequence to reference bits.
pub fn unpack<S: BitSource>(source: S) -> Vec<bool> {
    source.iter_bits().collect()
}

/// Returns the positions of set reference bits.
pub fn ones(bits: &[bool]) -> Vec<usize> {
    (0..bits.len()).filter(|&index| bits[index]).collect()
}

/// Combines two reference sequences bit by bit.
pub fn zip(a: &[bool], b: &[bool], function: impl Fn(bool, bool) -> bool) -> Vec<bool> {
    a.iter().zip(b).map(|(&a, &b)| function(a, b)).collect()
}

/// Checks that the unused bits of the last word are zero.
pub fn assert_clean(bits: &BitVec) {
    let stored: u32 = bits.as_words().iter().map(|word| word.count_ones()).sum();
    assert_eq!(stored as usize, bits.count_ones());
}
