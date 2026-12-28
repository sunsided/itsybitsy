//! Rank and select indexes compared with direct scans.

use itsybitsy::{
    BitVec,
    prelude::*,
    rank::{FenwickRank, PrefixRank, RankSelect},
};
use proptest::prelude::*;

use crate::common::{one, ones, pack};

proptest! {
    #[test]
    fn indexes_match_scans(bits in one(), updates in prop::collection::vec((any::<prop::sample::Index>(), any::<bool>()), 0..20)) {
        let mut bits = pack(&bits);
        let mut dynamic = FenwickRank::new(bits.clone());

        if !bits.is_empty() {
            for (index, bit) in updates {
                let index = index.index(bits.len());
                prop_assert_eq!(dynamic.set(index, bit), bits.bit(index));
                bits.set(index, bit);
            }
        }

        check(&bits, &dynamic, 7);
    }
}

/// Compares all indexes with scans at every `step`-th position and at the ends.
fn check(bits: &BitVec, dynamic: &FenwickRank, step: usize) {
    let (prefix, blocks) = (PrefixRank::new(bits), RankSelect::new(bits));
    assert_eq!(dynamic.bits(), bits);
    assert_eq!(prefix.count_ones(), bits.count_ones());
    assert_eq!(blocks.count_ones(), bits.count_ones());
    assert_eq!(dynamic.count_ones(), bits.count_ones());

    let (set, clear) = (
        bits.iter_ones().collect::<Vec<_>>(),
        bits.iter_zeros().collect::<Vec<_>>(),
    );
    let len = bits.len();

    for position in (0..len).step_by(step).chain([len, set.len(), clear.len()]) {
        let rank = set.partition_point(|&index| index < position);
        assert_eq!(prefix.rank1(position), rank);
        assert_eq!(blocks.rank1(position), rank);
        assert_eq!(dynamic.rank1(position), rank);
        assert_eq!(blocks.rank0(position), position - rank);

        let (one, zero) = (set.get(position).copied(), clear.get(position).copied());
        assert_eq!(
            [
                prefix.select1(position),
                blocks.select1(position),
                dynamic.select1(position)
            ],
            [one; 3]
        );
        assert_eq!(
            [
                prefix.select0(position),
                blocks.select0(position),
                dynamic.select0(position)
            ],
            [zero; 3]
        );
    }
}

#[test]
#[cfg_attr(miri, ignore = "too slow")]
fn several_superblocks() {
    for sparsity in [1, 2, 700] {
        let bits: BitVec = (0..200_000)
            .map(|index| index % sparsity == 0 || index > 150_000)
            .collect();
        check(&bits, &FenwickRank::new(bits.clone()), 509);
    }

    let zeros = BitVec::zeros(3 << 16);
    check(&zeros, &FenwickRank::new(zeros.clone()), 509);
}

#[test]
fn reference_example() {
    let bits = [true, false, true, true, false, false, true, false];
    assert_eq!(ones(&bits), [0, 2, 3, 6]);
    let index = RankSelect::new(pack(&bits));
    assert_eq!(
        (index.rank1(5), index.select1(2), index.select0(1)),
        (3, Some(3), Some(4))
    );
    assert_eq!(index.into_bits(), pack(&bits));
}
