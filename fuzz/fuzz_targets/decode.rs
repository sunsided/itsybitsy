//! Decodes arbitrary bytes. Whatever is accepted must encode to the same bytes again.
#![no_main]

use itsybitsy::{BitGrid, BitVec, SparseBitSet, prelude::*};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: (u8, &[u8])| {
    // The header is fixed, so that the fuzzer spends its time behind it.
    let (kind, rest) = input;
    let mut bytes = vec![b'I', b'T', b'S', b'Y', 1, kind % 4, 0, 0];
    bytes.extend_from_slice(rest);

    if let Ok(bits) = BitVec::from_bytes(&bytes) {
        assert_eq!(bits.to_bytes(), bytes);
    }

    if let Ok(grid) = BitGrid::<2>::from_bytes(&bytes) {
        assert_eq!(grid.to_bytes(), bytes);
        assert_eq!(grid.iter_ones().count(), grid.count_ones());
    }

    if let Ok(set) = SparseBitSet::from_bytes(&bytes) {
        assert_eq!(set.to_bytes(), bytes);
        assert_eq!(set.iter().count() as u64, set.len());
    }
});
