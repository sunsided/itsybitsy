//! Owned types, expressions, iteration and state transitions.

use std::panic::{AssertUnwindSafe, catch_unwind};

use fixedbitset::FixedBitSet;
use itsybitsy::{BitBox, BitSet, BitVec, bitset, bitvec, prelude::*};
use proptest::prelude::*;

use crate::common::{assert_clean, one, ones, pack, three, two, unpack, zip};

/// The length must be exact for every start and end of the words that are left.
#[test]
fn iterator_length_is_exact_in_long_sequences() {
    let bits: BitVec = (0..2100).map(|index| index % 40 == 7).collect();
    let mut from_front = bits.iter_ones();

    for left in (0..bits.count_ones()).rev() {
        from_front.next();
        assert_eq!(from_front.len(), left);
        let mut from_both = from_front.clone();

        for left in (0..left).rev() {
            from_both.next_back();
            assert_eq!(from_both.len(), left);
        }
    }

    assert_eq!(from_front.next(), None);
}

/// The length must not include the ones that follow the end of a view in memory.
#[test]
fn iterator_length_ignores_bits_past_the_end() {
    let memory = BitVec::repeat(true, 1200);

    for range in [0..1100, 5..1105, 0..600, 0..100, 0..1] {
        let bits = memory.slice(range);
        let mut rest = bits.iter_ones();

        for left in (0..bits.len()).rev() {
            rest.next();
            assert_eq!(rest.len(), left);
        }

        assert_eq!(rest.next(), None);
        assert_eq!(bits.iter_zeros().len(), 0);
    }
}

proptest! {
    #[test]
    fn reductions_match_reference(bits in one()) {
        let packed = pack(&bits);
        let ones = ones(&bits);

        prop_assert_eq!(packed.count_ones(), ones.len());
        prop_assert_eq!(packed.count_zeros(), bits.len() - ones.len());
        prop_assert_eq!(packed.any(), !ones.is_empty());
        prop_assert_eq!(packed.none(), ones.is_empty());
        prop_assert_eq!(packed.all(), ones.len() == bits.len());
        prop_assert_eq!(packed.first_one(), ones.first().copied());
        prop_assert_eq!(packed.last_one(), ones.last().copied());
        prop_assert_eq!(packed.first_zero(), bits.iter().position(|&bit| !bit));
        prop_assert_eq!(packed.last_zero(), bits.iter().rposition(|&bit| !bit));
        prop_assert_eq!(unpack(&packed), bits);
    }

    #[test]
    fn iterators_match_reference(bits in one(), from_front in prop::collection::vec(any::<bool>(), 0..40)) {
        let packed = pack(&bits);
        let expected = ones(&bits);
        prop_assert_eq!(packed.iter_ones().collect::<Vec<_>>(), expected.clone());
        prop_assert!(packed.iter_ones().rev().eq(expected.iter().rev().copied()));
        prop_assert!(packed.iter_zeros().eq((0..bits.len()).filter(|&index| !bits[index])));
        prop_assert!(packed.iter_bits().rev().eq(bits.iter().rev().copied()));

        let mut actual = packed.iter_ones();
        let mut reference = expected.into_iter();

        for front in from_front {
            if front {
                prop_assert_eq!(actual.next(), reference.next());
            } else {
                prop_assert_eq!(actual.next_back(), reference.next_back());
            }

            prop_assert_eq!(actual.len(), reference.len());
        }

        // `for_each` uses the specialized `fold`, which must continue from any state.
        let mut rest = Vec::new();
        actual.for_each(|index| rest.push(index));
        prop_assert_eq!(rest, reference.collect::<Vec<_>>());
    }

    #[test]
    fn rank_and_select_match_reference(bits in one(), index in any::<prop::sample::Index>()) {
        let packed = pack(&bits);
        let index = index.index(bits.len() + 1);
        let rank = bits[..index].iter().filter(|&&bit| bit).count();
        prop_assert_eq!(packed.rank1(index), rank);
        prop_assert_eq!(packed.rank0(index), index - rank);
        prop_assert_eq!(packed.select1(index), ones(&bits).get(index).copied());
        prop_assert_eq!(packed.select0(index), packed.iter_zeros().nth(index));
    }

    #[test]
    fn set_operations_match_fixedbitset((a, b) in two()) {
        let (x, y) = (pack(&a), pack(&b));
        let mut fx = FixedBitSet::with_capacity(a.len());
        let mut fy = FixedBitSet::with_capacity(a.len());
        fx.extend(ones(&a));
        fy.extend(ones(&b));

        prop_assert_eq!(x.intersection_count(&y), fx.intersection_count(&fy));
        prop_assert_eq!(x.hamming_distance(&y), fx.symmetric_difference_count(&fy));
        prop_assert_eq!(x.is_subset_of(&y), fx.is_subset(&fy));
        prop_assert_eq!(x.contains_all(&y), fx.is_superset(&fy));
        prop_assert_eq!(x.is_disjoint(&y), fx.is_disjoint(&fy));
        prop_assert_eq!(x.intersects(&y), !fx.is_disjoint(&fy));
        prop_assert_eq!(x.bits_eq(&y), a == b);
        prop_assert!((&x & &y).is_subset_of(&x));
        prop_assert!((&x | &y).contains_all(&x));
    }

    #[test]
    fn expressions_match_reference((a, b, c) in three()) {
        let (x, y, z) = (pack(&a), pack(&b), pack(&c));
        let expected: Vec<bool> = (0..a.len()).map(|i| (a[i] && b[i]) || (c[i] ^ !b[i])).collect();
        let expression = (&x & &y) | (&z ^ !&y);
        prop_assert_eq!(expression.count_ones(), ones(&expected).len());
        prop_assert_eq!(unpack(expression), expected.clone());

        let mut target = BitVec::repeat(true, a.len());
        expression.write_into(&mut target);
        assert_clean(&target);
        prop_assert_eq!(unpack(&target), expected);

        target.assign(!&x);
        assert_clean(&target);
        target |= &x;
        prop_assert!(target.all());
        target ^= &y;
        prop_assert_eq!(&target, &(!&y).to_bitvec());
        target &= !&z;
        prop_assert_eq!(unpack(&target), zip(&b, &c, |b, c| !b && !c));
    }

    #[test]
    fn transitions_can_be_undone((state, adds, deletes) in three()) {
        let before = BitBox::from(pack(&state));
        let (adds, deletes) = (pack(&adds), pack(&deletes));
        let expected = ((&before & !&deletes) | &adds).to_bitvec();

        let mut effects = before.clone();
        effects.apply_effects(&adds, &deletes);
        prop_assert!(effects.bits_eq(&expected));

        let mut delta = before.clone();
        let changes = delta.apply_delta(&adds, &deletes);
        prop_assert_eq!(&delta, &effects);
        prop_assert!(changes.bits_eq(&before ^ &expected));

        delta ^= &changes;
        prop_assert_eq!(delta, before);
    }

    #[test]
    fn transitions_work_on_unaligned_views((state, adds, deletes) in three(), offset in 0..70_usize) {
        let (state, adds, deletes) = (BitBox::from(pack(&state)), pack(&adds), pack(&deletes));
        let range = offset..offset + adds.len();
        let mut expected = state.clone();
        let expected_changes = expected.apply_delta(&adds, &deletes);

        // The bits around the view are ones and must stay ones.
        let mut memory = BitVec::repeat(true, range.end + 5);
        let mut changes = memory.clone();
        memory.slice_mut(range.clone()).copy_from(&state);
        let mut effects = memory.clone();
        effects.slice_mut(range.clone()).apply_effects(&adds, &deletes);
        memory.slice_mut(range.clone()).apply_delta_into(&adds, &deletes, &mut changes.slice_mut(range.clone()));

        prop_assert_eq!(memory.slice(range.clone()), &expected);
        prop_assert_eq!(changes.slice(range.clone()), &expected_changes);
        prop_assert_eq!(memory.count_zeros(), expected.count_zeros());
        prop_assert_eq!(changes.count_zeros(), expected_changes.count_zeros());
        prop_assert_eq!(effects, memory);
    }

    #[test]
    fn vector_edits_match_vec(bits in one(), edits in prop::collection::vec((0..9_u8, any::<prop::sample::Index>(), any::<bool>()), 0..30)) {
        let mut reference = bits;
        let mut packed = pack(&reference);

        for (edit, index, bit) in edits {
            edit_both(&mut packed, &mut reference, edit, index, bit);
            assert_clean(&packed);
            prop_assert_eq!(packed.len(), reference.len());
        }

        prop_assert_eq!(unpack(&packed), reference);
    }
}

/// Applies the same edit to a [`BitVec`] and a `Vec<bool>`.
fn edit_both(
    packed: &mut BitVec,
    reference: &mut Vec<bool>,
    edit: u8,
    index: prop::sample::Index,
    bit: bool,
) {
    let position = index.index(reference.len() + 1);

    match edit {
        0 => {
            packed.push(bit);
            reference.push(bit);
        }
        1 => assert_eq!(packed.pop(), reference.pop()),
        2 => {
            packed.insert(position, bit);
            reference.insert(position, bit);
        }
        3 if position < reference.len() => {
            assert_eq!(packed.remove(position), reference.remove(position));
        }
        4 if position < reference.len() => {
            assert_eq!(
                packed.swap_remove(position),
                reference.swap_remove(position)
            );
        }
        5 => {
            packed.truncate(position);
            reference.truncate(position);
        }
        6 => {
            packed.resize(position + 70, bit);
            reference.resize(position + 70, bit);
        }
        7 => assert_eq!(
            unpack(packed.split_off(position)),
            reference.split_off(position)
        ),
        8 => {
            let copy = packed.clone();
            packed.extend_from_source(!&copy);
            let copy: Vec<bool> = reference.iter().map(|bit| !bit).collect();
            reference.extend(copy);
        }
        _ => {}
    }
}

#[test]
fn fixed_set_operations() {
    const A: BitSet![100] = bitset![100; 1, 64, 99];
    const B: BitSet![100] = bitset![100; 1, 2];
    const UNION: BitSet![100] = A.union(&B);

    assert!(UNION.iter_ones().eq([1, 2, 64, 99]));
    assert_eq!(A.intersection(&B), bitset![100; 1]);
    assert_eq!(A.difference(&B), bitset![100; 64, 99]);
    assert_eq!(A.symmetric_difference(&B), bitset![100; 2, 64, 99]);
    assert_eq!(A.complement().count_ones(), 97);
    assert_eq!(<BitSet![100]>::FULL.count_ones(), 100);
    assert!(<BitSet![0]>::FULL.is_empty());
    assert!(!A.contains(100));
    assert_eq!(BitSet::from_source(A | B), UNION);
    assert_eq!([1, 2, 64, 99].into_iter().collect::<BitSet![100]>(), UNION);
    assert_eq!(format!("{B:?}"), "{1, 2}");
}

#[test]
fn fixed_set_members() {
    let mut set = <BitSet![70]>::new();
    assert!(set.insert(69));
    assert!(!set.insert(69));
    assert!(!set.toggle(69));
    assert!(set.toggle(3));
    assert!(set.remove(3));
    assert!(!set.remove(3));
    set.set(5, true);
    assert!(set.iter_ones().eq([5]));
    set.clear();
    assert!(set.is_empty());
}

#[test]
fn boxed_set_members() {
    let mut set = BitBox::from_members(70, [3, 69]);
    assert!(!set.insert(69));
    assert!(!set.contains(70));
    assert!(!set.toggle(69));
    assert!(set.remove(3));
    assert!(set.is_empty());
    assert_eq!(BitBox::full(70).count_ones(), 70);
}

#[test]
fn macros_build_vectors() {
    assert!(bitvec![].is_empty());
    assert_eq!(format!("{:?}", bitvec![1, 0, 1]), "[1, 0, 1]");
    assert_eq!(bitvec![1; 3], bitvec![1, 1, 1]);
    assert!(bitvec![0, 1][1]);
}

/// Asserts that `action` panics.
fn assert_panics<R>(action: impl FnOnce() -> R) {
    assert!(catch_unwind(AssertUnwindSafe(action)).is_err());
}

#[test]
fn misuse_panics() {
    let (short, long) = (BitVec::zeros(10), BitVec::zeros(11));
    assert_panics(|| (&short & &long).count_ones());
    assert_panics(|| short.is_subset_of(&long));
    assert_panics(|| short.clone().assign(&long));
    assert_panics(|| short.clone().apply_effects(&short, &long));
    assert_panics(|| {
        short
            .clone()
            .apply_delta_into(&short, &short, &mut long.clone());
    });
    assert_panics(|| short.bit(10));
    assert_panics(|| short.clone().set(10, true));
    assert_panics(|| short.rank1(11));
    assert_panics(|| BitBox::empty(10).insert(10));
    assert_panics(|| <BitSet![10]>::new().insert(10));
    assert_panics(|| <BitSet![10]>::from_source(&long));
}

#[test]
fn grow_and_set_fills_with_zeros() {
    for (start, index) in [
        (0, 0),
        (0, 63),
        (0, 64),
        (5, 5),
        (64, 64),
        (64, 700),
        (700, 9),
    ] {
        for bit in [false, true] {
            let mut bits = BitVec::repeat(true, start);
            let mut expected = vec![true; start];
            bits.grow_and_set(index, bit);
            expected.resize(start.max(index + 1), false);
            expected[index] = bit;
            assert_eq!(bits, expected.into_iter().collect::<BitVec>());
        }
    }
}

#[test]
#[should_panic(expected = "overflows")]
fn grow_and_set_rejects_the_last_index() {
    BitVec::new().grow_and_set(usize::MAX, true);
}
