//! Kani proofs of the low-level primitives. Run them with `task kani`.

use crate::order::{BitOrder, Lsb0, Msb0};
use crate::view::ViewBits;
use crate::word::{
    WORD_BITS, Word, bit_mask, low_mask, select_in_word, tail_mask, word_mask, words_for,
};

/// Masks select exactly the bits that belong to a sequence.
#[kani::proof]
fn masks_match_lengths() {
    let bits: usize = kani::any();
    kani::assume(bits > 0);
    let words = words_for(bits);
    let in_last = bits - (words - 1) * WORD_BITS;

    assert!((1..=WORD_BITS).contains(&in_last));
    assert_eq!(tail_mask(bits), low_mask(in_last));
    assert_eq!(word_mask(bits, words - 1), low_mask(in_last));
    assert_eq!(low_mask(in_last).count_ones() as usize, in_last);
    assert_eq!(bit_mask(bits).trailing_zeros() as usize, bits % WORD_BITS);
}

/// The selected bit is set and has the right number of ones below it.
#[kani::proof]
#[kani::unwind(9)]
fn select_finds_the_ranked_bit() {
    let word: Word = kani::any();
    let rank: u32 = kani::any();
    kani::assume(rank < word.count_ones());
    let position = select_in_word(word, rank);

    assert!(position < WORD_BITS);
    assert!(word & bit_mask(position) != 0);
    assert_eq!((word & low_mask(position)).count_ones(), rank);
}

/// Storing a field changes only its own bits, and loading returns the stored value.
fn fields_round_trip<O: BitOrder>() {
    let original: [u8; 3] = kani::any();
    let mut data = original;
    let start: usize = kani::any();
    let len: usize = kani::any();
    kani::assume(start <= 24 && len <= 16 && len <= 24 - start);
    let value: u16 = kani::any();
    kani::assume(u32::from(value) < 1 << len);
    let big_endian: bool = kani::any();
    let mut field = data.view_bits_mut::<O>().slice(start..start + len);

    if big_endian {
        field.store_be(value);
        assert_eq!(field.load_be::<u16>(), value);
    } else {
        field.store_le(value);
        assert_eq!(field.load_le::<u16>(), value);
    }

    let other: usize = kani::any();
    kani::assume(other < 24 && !(start..start + len).contains(&other));
    assert_eq!(
        data.view_bits::<O>().load_bits(other, 1),
        original.view_bits::<O>().load_bits(other, 1)
    );
}

/// Field round trips, least significant bit first.
#[kani::proof]
#[kani::unwind(10)]
fn fields_round_trip_lsb0() {
    fields_round_trip::<Lsb0>();
}

/// Field round trips, most significant bit first.
#[kani::proof]
#[kani::unwind(10)]
fn fields_round_trip_msb0() {
    fields_round_trip::<Msb0>();
}

/// Packing a location into a slice pointer loses nothing.
#[cfg(feature = "bitslice")]
#[kani::proof]
fn slice_locations_round_trip() {
    use crate::slice::Location;

    let memory = [0_u64; 2];
    let index: usize = kani::any();
    let start: usize = kani::any();
    let len: usize = kani::any();
    kani::assume(index < 2 && start < 64 && len <= usize::MAX >> 3);
    let location = Location {
        memory: &raw const memory[index],
        start,
        len,
    };

    assert_eq!(Location::decode(location.encode()), location);
}
