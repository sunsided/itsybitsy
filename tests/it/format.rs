//! Encoding, decoding, and rejection of malformed input.

use itsybitsy::{
    BitBox, BitGrid, BitSet, BitVec, SparseBitSet, bitset, bitvec, format::DecodeError, prelude::*,
};
use proptest::prelude::*;

use crate::common::{one, pack};

/// Decodes as every type; must not panic, hang or allocate excessively.
fn decode_all(bytes: &[u8]) {
    let _ = BitVec::from_bytes(bytes);
    let _ = <BitSet![9]>::from_bytes(bytes);
    let _ = BitGrid::<1>::from_bytes(bytes);
    let _ = SparseBitSet::from_bytes(bytes).map(|set| set.len());

    if let Ok(grid) = BitGrid::<2>::from_bytes(bytes) {
        assert_eq!(grid.iter_ones().count(), grid.count_ones());
        assert_eq!(grid.transposed().transposed(), grid);
        assert_eq!(grid.to_bytes(), bytes);
    }
}

/// Builds a header.
fn header(kind: u8, length: u64) -> Vec<u8> {
    let mut bytes = vec![b'I', b'T', b'S', b'Y', 1, kind, 0, 0];
    bytes.extend(length.to_le_bytes());

    bytes
}

/// Appends 16-bit integers after a chunk header.
fn chunk(form: u8, count: u32, members: &[u16]) -> Vec<u8> {
    let mut bytes = header(3, 1);
    bytes.extend([7, 0, form, 0]);
    bytes.extend(count.to_le_bytes());
    bytes.extend(members.iter().flat_map(|member| member.to_le_bytes()));

    bytes
}

proptest! {
    #[test]
    fn dense_round_trips(bits in one()) {
        let packed = pack(&bits);
        let bytes = packed.to_bytes();
        prop_assert_eq!(bytes.len(), 16 + bits.len().div_ceil(8));
        prop_assert_eq!(&BitVec::from_bytes(&bytes).unwrap(), &packed);
        prop_assert!(BitBox::from_bytes(&bytes).unwrap().bits_eq(&packed));

        for end in [0, 3, 15, bytes.len() - 1] {
            prop_assert!(BitVec::from_bytes(&bytes[..end]).is_err());
        }
    }

    #[test]
    fn grids_round_trip(height in 0_usize..6, width in 0_usize..80, seed: usize) {
        let grid = BitGrid::from_fn([height, width], |[y, x]| (y * 31 + x * 17 + seed % 97) % 3 == 0);
        prop_assert_eq!(BitGrid::from_bytes(&grid.to_bytes()), Ok(grid));
    }

    #[test]
    fn damaged_input_is_handled(position in any::<prop::sample::Index>(), value: u8, which in 0..4_usize) {
        let sparse: SparseBitSet = [1, 2, 3, 70_000].into_iter().collect();
        let mut runs: SparseBitSet = (0..100).chain(200..300).collect();
        runs.optimize();
        let grid = BitGrid::from_fn([3, 11], |[y, x]| y == x);
        let mut bytes = [bitvec![1, 0, 1, 1, 0, 0, 1, 0, 1].to_bytes(), sparse.to_bytes(), runs.to_bytes(), grid.to_bytes()][which].clone();
        let position = position.index(bytes.len());
        bytes[position] = value;
        decode_all(&bytes);
        decode_all(&bytes[..position]);
    }
}

#[test]
fn layouts_are_stable() {
    assert_eq!(
        bitset![9; 0, 8].to_bytes(),
        [header(1, 9), vec![1, 1]].concat()
    );
    assert_eq!(
        <BitSet![9]>::from_bytes(&bitset![9; 0, 8].to_bytes()),
        Ok(bitset![9; 0, 8])
    );

    let grid = BitGrid::from_fn([2, 9], |[y, x]| x == 8 * y);
    let mut expected = header(2, 18);
    expected.extend([2, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0]);
    expected.extend([1, 0, 0, 1]);
    assert_eq!(grid.to_bytes(), expected);

    let sparse: SparseBitSet = [0x0007_0003, 0x0007_0102].into_iter().collect();
    assert_eq!(sparse.to_bytes(), chunk(0, 2, &[3, 0x102]));
}

#[test]
fn malformed_dense_input_is_rejected() {
    let decode = |bytes: &[u8]| BitVec::from_bytes(bytes).unwrap_err();
    assert_eq!(decode(b"nope"), DecodeError::Magic);
    assert_eq!(decode(b"ITSY\x02\x01"), DecodeError::Version(2));
    assert_eq!(decode(&header(3, 0)), DecodeError::Kind(3));
    assert_eq!(decode(&header(1, u64::MAX)), DecodeError::Length);
    assert_eq!(
        decode(&[header(1, 3), vec![0b1000]].concat()),
        DecodeError::Reserved
    );
    assert_eq!(
        decode(&[header(1, 3), vec![1, 0]].concat()),
        DecodeError::Length
    );
    assert_eq!(
        <BitSet![9]>::from_bytes(&header(1, 0)),
        Err(DecodeError::Shape)
    );
}

#[test]
fn malformed_sparse_input_is_rejected() {
    let decode = |bytes: &[u8]| SparseBitSet::from_bytes(bytes);
    assert!(decode(&chunk(0, 2, &[1, 2])).is_ok());
    assert!(decode(&chunk(2, 2, &[1, 2, 4, 4])).is_ok());

    for bytes in [
        chunk(0, 0, &[]),
        chunk(0, 2, &[2, 2]),
        chunk(1, 1, &[0; 4096]),
        chunk(2, 1, &[2, 1]),
        chunk(2, 2, &[1, 2, 3, 4]),
        chunk(2, 2, &[5, 6, 1, 2]),
        chunk(3, 1, &[1]),
    ] {
        assert_eq!(decode(&bytes), Err(DecodeError::Members), "{bytes:?}");
    }

    assert_eq!(
        decode(&header(3, u64::from(u32::MAX))),
        Err(DecodeError::Length)
    );
    let mut twice = chunk(0, 1, &[1]);
    twice.extend_from_within(16..);
    twice[8] = 2;
    assert_eq!(decode(&twice), Err(DecodeError::Members));
}

#[test]
fn empty_grids_with_many_rows_are_harmless() {
    let mut bytes = header(2, 0);
    bytes.extend(2_u32.to_le_bytes());
    bytes.extend((1_u64 << (usize::BITS - 4)).to_le_bytes());
    bytes.extend(0_u64.to_le_bytes());
    let grid = BitGrid::<2>::from_bytes(&bytes).unwrap();
    assert!(grid.is_empty() && grid.iter_ones().next().is_none());
    assert_eq!(grid.shifted(1, 1), grid);
    decode_all(&bytes);
}

#[cfg(feature = "serde")]
#[test]
fn serde_round_trips() {
    /// Serializes to JSON and back.
    fn check<T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug>(
        value: &T,
    ) {
        let json = serde_json::to_string(value).unwrap();
        assert_eq!(&serde_json::from_str::<T>(&json).unwrap(), value);
    }

    check(&bitvec![1, 0, 1]);
    check(&BitBox::from_members(100, [3, 99]));
    check(&bitset![70; 1, 69]);
    check(&BitGrid::from_fn([3, 70], |[y, x]| x > y));
    check(&[5, 1 << 20].into_iter().collect::<SparseBitSet>());
    assert!(serde_json::from_str::<BitVec>("[1, 2, 3]").is_err());
}

#[cfg(feature = "rayon")]
#[test]
#[cfg_attr(miri, ignore = "too slow")]
fn parallel_matches_serial() {
    for len in [0, 100, 1 << 20, 3_333_333] {
        let a: BitVec = (0..len).map(|index| index * index % 7 == 1).collect();
        let b: BitVec = (0..len).map(|index| index % 3 == 1).collect();
        let expression = &a ^ !&b;
        assert_eq!(expression.par_count_ones(), expression.count_ones());

        let mut target = BitVec::repeat(true, len);
        expression.par_write_into(&mut target);
        assert_eq!(target, expression.to_bitvec());

        let mut target = BitVec::repeat(true, len + 3);
        expression.par_write_into(&mut target.slice_mut(3..));
        assert_eq!(target.slice(3..), expression);
        assert_eq!(target.slice(..3).count_ones(), 3);
    }
}

/// Encodes a sparse set of one chunk with the given runs, valid or not.
fn encode_runs(runs: &[[u16; 2]]) -> Vec<u8> {
    let count = u32::try_from(runs.len()).unwrap();
    let mut bytes = b"ITSY\x01\x03\0\0\x01\0\0\0\0\0\0\0\0\0\x02\0".to_vec();
    bytes.extend(count.to_le_bytes());
    bytes.extend(runs.iter().flatten().flat_map(|end| end.to_le_bytes()));

    bytes
}

#[test]
fn runs_must_be_ordered_and_separate() {
    let valid = SparseBitSet::from_bytes(&encode_runs(&[[1, 5], [7, 7], [9, u16::MAX]])).unwrap();
    assert!(valid.iter().eq((1..=5).chain([7]).chain(9..=65_535)));

    for (name, runs) in [
        ("overlapping", [[1, 5], [3, 7]]),
        ("adjacent", [[1, 5], [6, 7]]),
        ("sharing an end", [[1, 5], [5, 7]]),
        ("out of order", [[3, 7], [0, 1]]),
        ("reversed", [[5, 1], [7, 8]]),
        ("behind the last value", [[1, u16::MAX], [0, 0]]),
    ] {
        let decoded = SparseBitSet::from_bytes(&encode_runs(&runs));
        assert_eq!(decoded, Err(DecodeError::Members), "{name}");
    }
}
