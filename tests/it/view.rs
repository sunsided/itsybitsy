//! Views over all element types and both bit orders, compared with `bitvec`.

use bitvec::field::BitField;
use bitvec::slice::BitSlice;
use itsybitsy::{BitOrder, BitStore, Lsb0, Msb0, View, prelude::*};
use proptest::prelude::*;

use crate::common::{bools, pack, unpack};

/// Memory for the views: 40 bytes fill several words of every element type.
const BYTES: usize = 40;

/// Converts bytes to elements of another width in native byte order.
macro_rules! elements {
    ($type:ty, $bytes:expr) => {
        $bytes
            .as_chunks::<{ size_of::<$type>() }>()
            .0
            .iter()
            .map(|chunk| <$type>::from_ne_bytes(*chunk))
            .collect::<Vec<$type>>()
    };
}

/// Generates the same checks for one element type and bit order.
macro_rules! view_tests {
    ($name:ident, $type:ty, $order:ident) => {
        mod $name {
            use super::*;

            proptest! {
                #[test]
                fn reads_match_references(bytes in prop::collection::vec(any::<u8>(), BYTES), range in range(BYTES * 8)) {
                    let data = elements!($type, bytes);
                    let actual = data.view_bits::<$order>().slice(range.clone());
                    let reference: Vec<bool> = range.clone().map(|index| naive_bit::<_, $order>(&data, index)).collect();
                    prop_assert_eq!(unpack(actual), reference.clone());
                    prop_assert_eq!(actual.to_bitvec(), pack(&reference));

                    // `bitvec` 1.1.1 does not pass Miri.
                    if cfg!(miri) {
                        return Ok(());
                    }

                    let expected = &BitSlice::<_, bitvec::order::$order>::from_slice(&data)[range.clone()];
                    prop_assert_eq!(actual.count_ones(), expected.count_ones());
                    prop_assert!(actual.iter_ones().eq(expected.iter_ones()));

                    if (1..=32).contains(&range.len()) {
                        prop_assert_eq!(actual.load_le::<u32>(), expected.load_le::<u32>());
                        prop_assert_eq!(actual.load_be::<u32>(), expected.load_be::<u32>());
                    }

                    if (1..=128).contains(&range.len()) {
                        prop_assert_eq!(actual.load_le::<u128>(), expected.load_le::<u128>());
                        prop_assert_eq!(actual.load_be::<u128>(), expected.load_be::<u128>());
                    }
                }

                #[test]
                #[cfg_attr(miri, ignore = "`bitvec` 1.1.1 does not pass Miri")]
                fn stores_match_bitvec(bytes in prop::collection::vec(any::<u8>(), BYTES), range in range(BYTES * 8), value: u128) {
                    let range = range.start..range.end.min(range.start + 128);
                    prop_assume!(!range.is_empty());
                    let mut actual = elements!($type, bytes);
                    let mut expected = actual.clone();
                    actual.view_bits_mut::<$order>().slice(range.clone()).store_le(value);
                    BitSlice::<_, bitvec::order::$order>::from_slice_mut(&mut expected)[range.clone()].store_le(value);
                    prop_assert_eq!(&actual, &expected);

                    let value = !value;
                    actual.view_bits_mut::<$order>().slice(range.clone()).store_be(value);
                    BitSlice::<_, bitvec::order::$order>::from_slice_mut(&mut expected)[range].store_be(value);
                    prop_assert_eq!(&actual, &expected);
                }

                #[test]
                fn edits_match_reference(bytes in prop::collection::vec(any::<u8>(), BYTES), range in range(BYTES * 8), edit in 0..10_u8, amount in any::<prop::sample::Index>(), other in bools(BYTES * 8)) {
                    let mut data = elements!($type, bytes);
                    let mut expected = unpack(data.view_bits::<$order>());
                    let mut view = data.view_bits_mut::<$order>();
                    edit_both(view.slice_mut(range.clone()), &mut expected[range.clone()], edit, amount, &other[range]);
                    prop_assert_eq!(unpack(data.view_bits::<$order>()), expected);
                }

                #[test]
                fn domains_cover_the_view(bytes in prop::collection::vec(any::<u8>(), BYTES), range in range(BYTES * 8)) {
                    let data = elements!($type, bytes);
                    let view = data.view_bits::<$order>().slice(range.clone());
                    let domain = view.domain();
                    let bits = |element: $type| element.count_ones() as usize;
                    let partial = [domain.head, domain.tail];
                    let covered = partial.iter().flatten().map(|part| bits(part.mask)).sum::<usize>()
                        + domain.body.len() * <$type as BitStore>::BITS;
                    let set = partial.iter().flatten().map(|part| bits(part.mask & part.element)).sum::<usize>()
                        + domain.body.iter().copied().map(bits).sum::<usize>();
                    prop_assert_eq!(covered, range.len());
                    prop_assert_eq!(set, view.count_ones());
                }
            }
        }
    };
}

view_tests!(u8_lsb0, u8, Lsb0);
view_tests!(u8_msb0, u8, Msb0);
view_tests!(u16_lsb0, u16, Lsb0);
view_tests!(u16_msb0, u16, Msb0);
view_tests!(u32_lsb0, u32, Lsb0);
view_tests!(u32_msb0, u32, Msb0);
// `bitvec` supports `u64` memory on 64-bit targets only.
#[cfg(target_pointer_width = "64")]
view_tests!(u64_lsb0, u64, Lsb0);
#[cfg(target_pointer_width = "64")]
view_tests!(u64_msb0, u64, Msb0);

/// Reads one bit straight from the definition of the bit order.
fn naive_bit<T: BitStore, O: BitOrder>(data: &[T], index: usize) -> bool {
    let offset = index % T::BITS;
    let shift = if O::LSB_FIRST {
        offset
    } else {
        T::BITS - 1 - offset
    };

    data[index / T::BITS].to_u64() >> shift & 1 == 1
}

/// A random range inside `0..=len`.
fn range(len: usize) -> impl Strategy<Value = std::ops::Range<usize>> {
    (0..=len, 0..=len).prop_map(|(a, b)| a.min(b)..a.max(b))
}

/// Applies the same edit to a view and to reference bits.
fn edit_both<T: BitStore, O: BitOrder>(
    mut view: View<&mut [T], O>,
    expected: &mut [bool],
    edit: u8,
    amount: prop::sample::Index,
    other: &[bool],
) {
    let len = expected.len();
    let amount = amount.index(len + 1);

    match edit {
        0 => {
            view.reverse();
            expected.reverse();
        }
        1 => {
            view.rotate_left(amount);
            expected.rotate_left(amount);
        }
        2 => {
            view.rotate_right(amount);
            expected.rotate_right(amount);
        }
        3 => {
            view.shift_left(amount);
            expected.copy_within(amount.., 0);
            expected[len - amount..].fill(false);
        }
        4 => {
            view.shift_right(amount);
            expected.copy_within(..len - amount, amount);
            expected[..amount].fill(false);
        }
        5 => {
            view.fill(amount.is_multiple_of(2));
            expected.fill(amount.is_multiple_of(2));
        }
        6 => {
            view.copy_from(pack(other));
            expected.copy_from_slice(other);
        }
        7 => {
            view ^= &pack(other);
            expected
                .iter_mut()
                .zip(other)
                .for_each(|(bit, other)| *bit ^= other);
        }
        8 => {
            let count = (len - amount) / 2;
            view.copy_within(amount..amount + count, count);
            expected.copy_within(amount..amount + count, count);
        }
        _ if amount < len => {
            view.set(amount, true);
            view.swap(amount, 0);
            view.toggle(len - 1);
            expected[amount] = true;
            expected.swap(amount, 0);
            expected[len - 1] ^= true;
        }
        _ => {}
    }
}

proptest! {
    #[test]
    fn searches_match_reference(hay in (0_usize..200).prop_flat_map(bools), needle_range in (any::<prop::sample::Index>(), any::<prop::sample::Index>()), other in (0_usize..5).prop_flat_map(bools)) {
        let packed = pack(&hay);
        let (a, b) = (needle_range.0.index(hay.len() + 1), needle_range.1.index(hay.len() + 1));

        for needle in [&hay[a.min(b)..a.max(b)], &other[..]] {
            let view = packed.slice(..);
            let expected = (0..=hay.len()).find(|&start| hay[start..].starts_with(needle));
            prop_assert_eq!(view.find(pack(needle)), expected);
            prop_assert_eq!(view.contains(pack(needle)), expected.is_some());
            prop_assert_eq!(view.starts_with(pack(needle)), hay.starts_with(needle));
            prop_assert_eq!(view.ends_with(pack(needle)), hay.ends_with(needle));
        }
    }

    #[test]
    fn pieces_match_reference(bits in (0_usize..if cfg!(miri) { 90 } else { 300 }).prop_flat_map(bools), size in 1_usize..80) {
        let packed = pack(&bits);
        let view = packed.slice(..);
        prop_assert!(view.chunks(size).map(unpack).eq(bits.chunks(size).map(<[bool]>::to_vec)));
        prop_assert!(view.chunks(size).rev().map(unpack).eq(bits.chunks(size).rev().map(<[bool]>::to_vec)));
        prop_assert!(view.windows(size).map(unpack).eq(bits.windows(size).map(<[bool]>::to_vec)));
        prop_assert!(view.windows(size).rev().map(unpack).eq(bits.windows(size).rev().map(<[bool]>::to_vec)));
        prop_assert_eq!(view.chunks(size).len(), bits.chunks(size).len());
        prop_assert_eq!(view.windows(size).len(), bits.windows(size).len());
    }
}

#[test]
fn empty_needles_always_match() {
    let empty = itsybitsy::BitVec::new();
    let view = empty.slice(..);
    assert!(view.contains(&empty) && view.starts_with(&empty) && view.ends_with(&empty));
    assert!(!view.ends_with(itsybitsy::BitVec::zeros(1)));
}

#[test]
fn exclusive_views_split_at_elements() {
    let mut data = [0_u8; 4];
    let view = data.view_bits_mut::<Lsb0>().slice(3..30);
    let (mut left, mut right) = view.split_at_mut(13);
    left.fill(true);
    right.set(0, true);
    assert_eq!(data, [0b1111_1000, 0xFF, 1, 0]);

    let (empty, all) = data.view_bits_mut::<Lsb0>().slice(3..30).split_at_mut(0);
    assert_eq!((empty.len(), all.len()), (0, 27));
    assert_eq!(all.count_ones(), 14);
    let (all, empty) = data.view_bits_mut::<Lsb0>().slice(3..30).split_at_mut(27);
    assert_eq!((all.len(), empty.len()), (27, 0));
}

#[test]
#[should_panic(expected = "element boundaries")]
fn exclusive_views_do_not_share_elements() {
    let mut data = [0_u8; 4];
    let _ = data.view_bits_mut::<Lsb0>().split_at_mut(9);
}

#[test]
fn cell_views_share_elements() {
    let mut data = [0_u16; 2];
    let view = data.view_bits_cell::<Msb0>();
    let (mut left, mut right) = view.split_at(5);
    left.fill(true);
    right.set(26, true);
    left.toggle(0);
    assert_eq!(view.count_ones(), 5);
    assert_eq!(data, [0b0111_1000_0000_0000, 1]);
}

#[test]
fn cell_views_can_change_during_an_iteration() {
    for value in [false, true] {
        let mut data = [if value { 1 } else { u64::MAX }; 6];
        let view = data.view_bits_cell::<Lsb0>();
        let mut found = 0;

        for index in view.iter_ones() {
            assert!(index < view.len());
            found += 1;

            if index == 0 {
                view.slice(64..).fill(value);
            }
        }

        assert!(found >= 1);
        let mut backwards = view.iter_ones();
        view.slice(..).fill(value);
        while backwards.next_back().is_some() {}
    }
}
