//! Removes noise from a small image with an opening, then outlines what is left.

use itsybitsy::{BitGrid, grid::Neighborhood};

/// A solid shape and some single-pixel noise.
const IMAGE: [&str; 9] = [
    "..#..............#..",
    "......########......",
    ".....##########.....",
    ".#...##########.....",
    ".....##########...#.",
    ".....##########.....",
    "......########......",
    "...#................",
    "..............#.....",
];

/// Prints each stage.
fn main() {
    let shape = [IMAGE.len(), IMAGE[0].len()];
    let image = BitGrid::from_fn(shape, |[y, x]| IMAGE[y].as_bytes()[x] == b'#');
    println!("{image:?}\n");

    let opened = image.eroded(Neighborhood::Four).dilated(Neighborhood::Four);
    println!("{opened:?}\n");
    assert_eq!(image.hamming_distance(&opened), 6);

    let mut outline = opened.clone();
    outline ^= &opened.eroded(Neighborhood::Eight);
    println!("{outline:?}");
    assert!(outline.is_subset_of(&opened));
}
