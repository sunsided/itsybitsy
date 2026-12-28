//! Sparse sets compared with `BTreeSet`.

use std::collections::BTreeSet;

use itsybitsy::{BitVec, SparseBitSet, prelude::*};
use proptest::prelude::*;

/// Members in a few chunks: scattered values, long runs, and values close to the limits.
fn members() -> impl Strategy<Value = BTreeSet<u32>> {
    let bases = prop::sample::select(vec![0_u32, 1 << 16, 5 << 16, 0xFFFF_0000]);
    let run_length = if cfg!(miri) { 0_u32..10 } else { 0..12_000 };
    let run = (bases.clone(), 0_u32..60_000, run_length, 1_u32..4).prop_map(
        |(base, start, len, step)| {
            (0..len)
                .map(|index| base + (start + index * step) % 65_536)
                .collect::<Vec<_>>()
        },
    );
    let single = (bases, any::<u16>()).prop_map(|(base, low)| vec![base + u32::from(low)]);

    prop::collection::vec(prop_oneof![single, run], 0..if cfg!(miri) { 4 } else { 12 })
        .prop_map(|parts| parts.concat().into_iter().collect())
}

/// Builds the set, optionally with runs.
fn build(members: &BTreeSet<u32>, optimize: bool) -> SparseBitSet {
    let mut set: SparseBitSet = members.iter().copied().collect();

    if optimize {
        let before = set.memory();
        set.optimize();
        assert!(set.memory() <= before);
    }

    set
}

/// Checks that a set has exactly the expected members.
fn assert_members<'a>(set: &SparseBitSet, expected: impl IntoIterator<Item = &'a u32>) {
    let expected: Vec<u32> = expected.into_iter().copied().collect();
    assert_eq!(set.len(), expected.len() as u64);
    assert!(set.iter().eq(expected));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(if cfg!(miri) { 2 } else { 48 }))]

    #[test]
    fn set_operations_match_btree(a in members(), b in members(), optimize in any::<[bool; 2]>()) {
        let (x, y) = (build(&a, optimize[0]), build(&b, optimize[1]));
        assert_members(&x, &a);
        assert_members(&x.union(&y), a.union(&b));
        assert_members(&x.intersection(&y), a.intersection(&b));
        assert_members(&x.difference(&y), a.difference(&b));
        assert_members(&x.symmetric_difference(&y), a.symmetric_difference(&b));
        prop_assert_eq!(x.intersection_count(&y), a.intersection(&b).count() as u64);
        prop_assert_eq!(x.hamming_distance(&y), a.symmetric_difference(&b).count() as u64);
        prop_assert_eq!(x.is_disjoint(&y), a.is_disjoint(&b));
        prop_assert_eq!(x.is_subset_of(&y), a.is_subset(&b));
        prop_assert!(x.intersection(&y).is_subset_of(&x));
        prop_assert_eq!(&x, &build(&a, !optimize[0]));
        prop_assert_eq!(x == y, a == b);
        prop_assert_eq!(SparseBitSet::from_bytes(&x.to_bytes()), Ok(x));
    }

    #[test]
    fn edits_and_queries_match_btree(mut members in members(), optimize: bool, edits in prop::collection::vec((any::<prop::sample::Index>(), -2_i32..3, any::<bool>()), 0..if cfg!(miri) { 8 } else { 60 })) {
        let mut set = build(&members, optimize);
        let known: Vec<u32> = members.iter().copied().chain([0, u32::MAX]).collect();

        for (index, offset, insert) in edits {
            let value = known[index.index(known.len())].wrapping_add_signed(offset);
            let rank = members.range(..value).count() as u64;
            prop_assert_eq!(set.contains(value), members.contains(&value));
            prop_assert_eq!(set.rank(value), rank);
            prop_assert_eq!(set.select(rank), members.range(value..).next().copied());

            if insert {
                prop_assert_eq!(set.insert(value), members.insert(value));
            } else {
                prop_assert_eq!(set.remove(value), members.remove(&value));
            }
        }

        assert_members(&set, &members);
        prop_assert_eq!(set.first(), members.first().copied());
        prop_assert_eq!(set.select(set.len()), None);
    }
}

#[test]
#[cfg_attr(miri, ignore = "too slow")]
fn dense_conversions_round_trip() {
    let bits: BitVec = (0..200_001)
        .map(|index| index % 7 == 0 || (70_000..140_000).contains(&index))
        .collect();
    let set = SparseBitSet::from_source(&bits);
    assert_eq!(set.len(), bits.count_ones() as u64);
    assert_eq!(set.to_bitvec(bits.len()), bits);
}

#[test]
#[cfg_attr(miri, ignore = "too slow")]
fn dense_conversion_checks_the_length() {
    let array: SparseBitSet = [3, 65_536 + 9].into_iter().collect();
    let bitmap: SparseBitSet = (0..65_536 + 10_000)
        .filter(|value| value % 3 != 1)
        .collect();
    let mut runs: SparseBitSet = (5..65_536 + 20_000).collect();
    runs.optimize();

    for set in [array, bitmap, runs] {
        let last = set.select(set.len() - 1).unwrap() as usize;
        let bits = set.to_bitvec(last + 1);
        assert!(bits.iter_ones().eq(set.iter().map(|value| value as usize)));
        assert_eq!(set.to_bitvec(last + 70_000).iter_ones().last(), Some(last));

        for len in [0, 9, 65_536, last] {
            assert!(std::panic::catch_unwind(|| set.to_bitvec(len)).is_err());
        }
    }
}

#[test]
#[cfg_attr(miri, ignore = "too slow")]
fn forms_switch_at_the_limit() {
    let mut set: SparseBitSet = (0..4096).map(|index| index * 2).collect();
    assert_eq!(set.memory(), 8192);
    set.insert(1);
    assert_eq!((set.memory(), set.len()), (8192, 4097));
    set.remove(1);
    set.remove(0);
    assert_eq!(set.memory(), 4095 * 2);

    let mut full: SparseBitSet = (0..65_536).collect();
    full.optimize();
    assert_eq!((full.memory(), full.len()), (4, 65_536));
    assert_eq!(full.rank(65_535), 65_535);
    assert_eq!(full.select(65_535), Some(65_535));
    full.remove(100);
    assert_eq!((full.memory(), full.len()), (8192, 65_535));

    for value in 0..65_536 {
        full.remove(value);
    }

    assert!(full.is_empty());
}
