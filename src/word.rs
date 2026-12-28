//! The storage word and the index arithmetic around it.
//!
//! Every owned type stores bits in [`Word`]s, least significant bit first: bit `i` lives in
//! word `i / WORD_BITS` at position `i % WORD_BITS`.

/// The unsigned integer that owned types store bits in.
///
/// `u32` on 16-bit and 32-bit targets, where 64-bit shifts are library calls, and `u64`
/// everywhere else, WebAssembly included. Building with `--cfg itsybitsy_word32` forces `u32`.
#[cfg(any(
    itsybitsy_word32,
    all(not(target_pointer_width = "64"), not(target_family = "wasm"))
))]
pub type Word = u32;

/// The unsigned integer that owned types store bits in.
///
/// `u32` on 16-bit and 32-bit targets, where 64-bit shifts are library calls, and `u64`
/// everywhere else, WebAssembly included. Building with `--cfg itsybitsy_word32` forces `u32`.
#[cfg(not(any(
    itsybitsy_word32,
    all(not(target_pointer_width = "64"), not(target_family = "wasm"))
)))]
pub type Word = u64;

/// Number of bits in a [`Word`].
pub const WORD_BITS: usize = Word::BITS as usize;

/// Number of bits in a [`Block`], the unit of bulk evaluation.
pub const BLOCK_BITS: usize = 512;

/// Number of words in a [`Block`].
pub const BLOCK_WORDS: usize = BLOCK_BITS / WORD_BITS;

/// 512 consecutive bits. Fixed-size arrays let the compiler turn each step into SIMD code.
pub type Block = [Word; BLOCK_WORDS];

/// Returns how many words hold `bits` bits.
///
/// ```
/// use itsybitsy::{WORD_BITS, words_for};
///
/// assert_eq!(words_for(0), 0);
/// assert_eq!(words_for(WORD_BITS), 1);
/// assert_eq!(words_for(WORD_BITS + 1), 2);
/// ```
#[must_use]
#[inline]
pub const fn words_for(bits: usize) -> usize {
    bits.div_ceil(WORD_BITS)
}

/// Returns the word that has only the bit for `index` set.
#[inline]
pub(crate) const fn bit_mask(index: usize) -> Word {
    1 << (index % WORD_BITS)
}

/// Returns a word whose lowest `count` bits are set; `count` may be at most [`WORD_BITS`].
#[inline]
pub(crate) const fn low_mask(count: usize) -> Word {
    if count == 0 {
        0
    } else {
        Word::MAX >> (WORD_BITS - count)
    }
}

/// Returns the mask of the bits in use in the last word of a `bits`-long sequence.
///
/// All ones when the length is a multiple of the word size, zero length included.
#[inline]
pub(crate) const fn tail_mask(bits: usize) -> Word {
    Word::MAX >> ((WORD_BITS - bits % WORD_BITS) % WORD_BITS)
}

/// Returns the mask for word `index` of a `bits`-long sequence.
#[inline]
pub(crate) const fn word_mask(bits: usize, index: usize) -> Word {
    if index + 1 == words_for(bits) {
        tail_mask(bits)
    } else {
        Word::MAX
    }
}

/// Clears the unused bits in the last word of a `bits`-long sequence.
#[inline]
pub(crate) const fn clear_tail(words: &mut [Word], bits: usize) {
    if let Some(last) = words.last_mut() {
        *last &= tail_mask(bits);
    }
}

/// Panics unless `index < len`.
#[inline]
#[track_caller]
pub(crate) const fn check_index(index: usize, len: usize) {
    assert!(index < len, "bit index out of range");
}

/// Panics unless both lengths are equal.
#[inline]
#[track_caller]
pub(crate) const fn check_lengths(left: usize, right: usize) {
    assert!(left == right, "bit lengths differ");
}

/// Returns the position of the set bit in `word` that has `rank` set bits below it.
///
/// Halves the search range with population counts, so the cost does not depend on `rank`.
/// `rank` must be smaller than `word.count_ones()`.
#[inline]
pub(crate) const fn select_in_word(word: Word, rank: u32) -> usize {
    let mut rank = rank;
    let mut offset = 0;
    let mut width = WORD_BITS / 2;

    while width > 0 {
        let below = ((word >> offset) & low_mask(width)).count_ones();

        if rank >= below {
            rank -= below;
            offset += width;
        }

        width /= 2;
    }

    offset
}
