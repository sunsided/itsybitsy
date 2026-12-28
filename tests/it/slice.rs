//! `BitSlice` references compared with `[bool]` slices.

use itsybitsy::{BitBox, BitSlice, BitVec, Msb0, bitset, bitvec, prelude::*};
use proptest::prelude::*;

use crate::common::{bools, pack, unpack};

/// Random bits with two ordered positions in them.
fn ranges() -> impl Strategy<Value = (Vec<bool>, usize, usize)> {
    (0_usize..if cfg!(miri) { 150 } else { 700 }).prop_flat_map(|len| {
        (bools(len), 0..=len, 0..=len).prop_map(|(bits, a, b)| (bits, a.min(b), a.max(b)))
    })
}

proptest! {
    #[test]
    fn indexing_matches_bool_slices((mut bits, start, end) in ranges(), cut: prop::sample::Index) {
        let mut packed = pack(&bits);
        let cut = cut.index(end - start + 1);
        prop_assert_eq!(unpack(&packed[start..end]), &bits[start..end]);
        prop_assert_eq!(unpack(&packed[start..end][cut..]), &bits[start..end][cut..]);
        prop_assert_eq!(unpack(&packed[start..][..cut]), &bits[start..][..cut]);
        prop_assert_eq!(packed[..end].len(), end);
        prop_assert_eq!(&packed[..], &*packed);
        prop_assert_eq!(packed[start..end].count_ones(), packed.slice(start..end).count_ones());

        packed[start..end][cut..].fill(true);
        bits[start..end][cut..].fill(true);
        packed[..end] ^= BitVec::repeat(true, end);
        bits[..end].iter_mut().for_each(|bit| *bit = !*bit);
        packed[start..end].view_mut().reverse();
        bits[start..end].reverse();
        prop_assert_eq!(unpack(&packed), bits);
    }

    #[test]
    fn views_convert_both_ways(mut data: [u8; 6], start in 0..48_usize, len in 0..48_usize) {
        let end = (start + len).min(48);
        let mut expected = data;
        let view = data.view_bits::<Msb0>().slice(start..end);
        prop_assert_eq!(view.as_bitslice().view(), view);

        expected.view_bits_mut::<Msb0>().slice(start..end).store_be(0xA5A5_5A5A_u64);
        data.view_bits_mut::<Msb0>().slice(start..end).into_bitslice().store_be(0xA5A5_5A5A_u64);
        prop_assert_eq!(data, expected);
    }
}

#[test]
fn exclusive_references_can_be_split_and_reborrowed() {
    let mut data = [0_u16; 4];
    let whole: &mut BitSlice<u16> = data.view_bits_mut().into_bitslice();
    let (left, right) = whole.view_mut().slice(3..60).split_at_mut(29);
    let (left, right) = (left.into_bitslice(), right.into_bitslice());
    left.fill(true);
    right.set(0, true);
    left[1..4].store_le(0_u8);
    assert_eq!((left.count_ones(), right.count_ones()), (26, 1));
    assert_eq!(whole.count_ones(), 27);
}

#[test]
fn owned_types_dereference() {
    /// Takes any bits by reference.
    fn count(bits: &BitSlice) -> usize {
        bits.count_ones()
    }

    let set = BitBox::from_members(100, [1, 50, 99]);
    let fixed = bitset![100; 1, 50];
    assert_eq!(
        (count(&set), count(&set[2..]), count(&fixed[..=50])),
        (3, 2, 2)
    );
    assert_eq!((&set[..100] & &fixed[..]).count_ones(), 2);
    assert!(set[50..][0] && !set[..][0]);
    assert_eq!(format!("{:?}", &bitvec![1, 0, 1][1..]), "[0, 1]");
    assert!(BitVec::new()[..].is_empty());
}

#[test]
#[should_panic(expected = "out of range")]
fn ranges_are_checked() {
    let _ = &bitvec![1, 0][1..3];
}
