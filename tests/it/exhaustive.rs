//! Complete enumeration of small inputs.

use itsybitsy::{BitOrder, BitVec, Lsb0, Msb0, prelude::*};

/// Longest pattern to enumerate; Miri is too slow for all of them.
const MAX_BITS: usize = if cfg!(miri) { 4 } else { 12 };

/// Returns the lowest `len` bits of `pattern`.
fn bits(pattern: usize, len: usize) -> BitVec {
    (0..len).map(|index| pattern >> index & 1 == 1).collect()
}

#[test]
fn pairs_of_patterns() {
    let len = MAX_BITS / 2;

    for a in 0..1_usize << len {
        for b in 0..1_usize << len {
            let (x, y) = (bits(a, len), bits(b, len));
            assert_eq!(x.intersection_count(&y), (a & b).count_ones() as usize);
            assert_eq!(x.hamming_distance(&y), (a ^ b).count_ones() as usize);
            assert_eq!(x.is_subset_of(&y), a & !b == 0);
            assert_eq!(x.is_disjoint(&y), a & b == 0);
            assert_eq!((&x | &y).to_bitvec(), bits(a | b, len));
            assert_eq!((&x & !&y).to_bitvec(), bits(a & !b, len));
        }
    }
}

#[test]
fn slices_of_patterns() {
    for pattern in 0..1_usize << MAX_BITS {
        let all = bits(pattern, MAX_BITS);

        for start in 0..=MAX_BITS {
            for end in start..=MAX_BITS {
                let expected = pattern >> start & ((1 << (end - start)) - 1);
                let slice = all.slice(start..end);
                assert_eq!(slice.load_le::<u16>() as usize, expected);
                assert_eq!(slice.count_ones(), expected.count_ones() as usize);
            }
        }
    }
}

/// Stores and loads every value of up to 9 bits at every position of a small buffer.
fn field_round_trips<O: BitOrder>() {
    for width in 0..=MAX_BITS.min(9) {
        for start in 0..=24 - width {
            for value in 0..1_u16 << width {
                let mut data = [0x5A_u8; 3];
                data.view_bits_mut::<O>()
                    .slice(start..start + width)
                    .store_be(value);
                let view = data.view_bits::<O>();
                assert_eq!(view.slice(start..start + width).load_be::<u16>(), value);
                assert_eq!(
                    view.slice(..start),
                    [0x5A_u8; 3].view_bits::<O>().slice(..start)
                );
                assert_eq!(
                    view.slice(start + width..),
                    [0x5A_u8; 3].view_bits::<O>().slice(start + width..)
                );

                data.view_bits_mut::<O>()
                    .slice(start..start + width)
                    .store_le(value);
                let field = data.view_bits::<O>().slice(start..start + width);
                assert_eq!(field.load_le::<u16>(), value);
            }
        }
    }
}

#[test]
fn fields_in_both_orders() {
    field_round_trips::<Lsb0>();
    field_round_trips::<Msb0>();
}
