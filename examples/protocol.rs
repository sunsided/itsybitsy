//! Reads and rewrites the fields of an IPv4 header in place.

use itsybitsy::{BitView, Msb0, prelude::*};

/// The fixed part of an IPv4 header from 192.0.2.1 to 198.51.100.7.
const HEADER: [u8; 20] = [
    0x45, 0x00, 0x00, 0x54, 0x1C, 0x46, 0x40, 0x00, 0x40, 0x01, 0, 0, 192, 0, 2, 1, 198, 51, 100, 7,
];

/// Position of the fragment offset, which starts in the middle of a byte.
const FRAGMENT_OFFSET: std::ops::Range<usize> = 51..64;

/// Prints the main fields.
fn describe(header: BitView<'_, u8, Msb0>) {
    println!(
        "version {}, {} header bytes, {} bytes, ttl {}, fragment offset {}",
        header.slice(0..4).load_be::<u8>(),
        header.slice(4..8).load_be::<usize>() * 4,
        header.slice(16..32).load_be::<u16>(),
        header.slice(64..72).load_be::<u8>(),
        header.slice(FRAGMENT_OFFSET).load_be::<u16>(),
    );
}

/// Changes one field without touching its neighbours.
fn main() {
    let mut packet = HEADER;
    describe(packet.view_bits());

    packet
        .view_bits_mut::<Msb0>()
        .slice(FRAGMENT_OFFSET)
        .store_be(185_u16);
    describe(packet.view_bits());

    assert_eq!(packet[6..8], [0x40, 185]);
    assert_eq!(packet[..6], HEADER[..6]);
}
