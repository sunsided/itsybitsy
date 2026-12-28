//! Grids compared with naive per-cell implementations.

use itsybitsy::{BitGrid, grid::Neighborhood};
use proptest::prelude::*;

use crate::common::bools;

/// Heights and widths to try; Miri is too slow for large grids.
const SIZES: (std::ops::Range<usize>, std::ops::Range<usize>) = if cfg!(miri) {
    (0..3, 60..67)
} else {
    (0..75, 0..140)
};

/// Random two-dimensional grids that cross word boundaries.
fn grids() -> impl Strategy<Value = BitGrid<2>> {
    SIZES.prop_flat_map(|(height, width)| {
        bools(height * width)
            .prop_map(move |bits| BitGrid::from_fn([height, width], |[y, x]| bits[y * width + x]))
    })
}

/// Reads a cell at signed coordinates; cells outside are zero.
fn cell(grid: &BitGrid<2>, y: isize, x: isize) -> bool {
    match (usize::try_from(y), usize::try_from(x)) {
        (Ok(y), Ok(x)) => grid.get([y, x]).unwrap_or(false),
        _ => false,
    }
}

/// Collects the cells around `[y, x]`, without the cell itself.
fn neighbors(grid: &BitGrid<2>, [y, x]: [usize; 2], neighborhood: Neighborhood) -> Vec<bool> {
    let (y, x) = (y.cast_signed(), x.cast_signed());
    let offsets = (-1..=1).flat_map(|down| (-1..=1).map(move |right| (down, right)));

    offsets
        .filter(|&(down, right): &(isize, isize)| match neighborhood {
            Neighborhood::Four => down.abs() + right.abs() == 1,
            Neighborhood::Eight => down != 0 || right != 0,
        })
        .map(|(down, right)| cell(grid, y + down, x + right))
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(if cfg!(miri) { 1 } else { 64 }))]

    #[test]
    fn geometry_matches_cells(grid in grids(), down in -80_isize..80, right in -150_isize..150) {
        let [height, width] = grid.shape();
        prop_assert_eq!(grid.transposed(), BitGrid::from_fn([width, height], |[y, x]| grid.get([x, y]).unwrap()));
        prop_assert_eq!(grid.shifted(down, right), BitGrid::from_fn([height, width], |[y, x]| {
            cell(&grid, y.cast_signed() - down, x.cast_signed() - right)
        }));

        for x in 0..width {
            prop_assert!(grid.column(x).eq((0..height).map(|y| grid.get([y, x]).unwrap())));
            prop_assert_eq!(grid.column(x).len(), height);
        }
    }

    #[test]
    fn morphology_matches_cells(grid in grids()) {
        for neighborhood in [Neighborhood::Four, Neighborhood::Eight] {
            let around = |at| neighbors(&grid, at, neighborhood);
            let own = |at| grid.get(at).unwrap();
            prop_assert_eq!(grid.dilated(neighborhood), BitGrid::from_fn(grid.shape(), |at| own(at) || around(at).contains(&true)));
            prop_assert_eq!(grid.eroded(neighborhood), BitGrid::from_fn(grid.shape(), |at| own(at) && !around(at).contains(&false)));

            for at in grid.iter_ones().take(if cfg!(miri) { 3 } else { 50 }) {
                prop_assert_eq!(grid.neighbor_count(at, neighborhood), around(at).iter().filter(|&&bit| bit).count());
            }
        }
    }

    #[test]
    fn set_operations_match_cells(a in grids(), seed in any::<usize>()) {
        let b = BitGrid::from_fn(a.shape(), |[y, x]| (y * 7 + x * 3 + seed % 11) % 5 < 2);
        let both = |function: fn(bool, bool) -> bool| BitGrid::from_fn(a.shape(), |at| function(a.get(at).unwrap(), b.get(at).unwrap()));
        let and = both(|a, b| a && b);
        let mut result = a.clone();
        result &= &b;
        prop_assert_eq!(&result, &and);
        prop_assert_eq!(a.intersection_count(&b), and.count_ones());
        prop_assert_eq!(a.intersects(&b), and.any());
        prop_assert!(and.is_subset_of(&a));
        result = a.clone();
        result ^= &b;
        prop_assert_eq!(result.count_ones(), a.hamming_distance(&b));
        result |= &b;
        prop_assert_eq!(result, both(|a, b| a || b));
        result = a.clone();
        result.assign(!b.storage() & a.storage());
        prop_assert_eq!(&result, &both(|a, b| a && !b));
        result.invert();
        prop_assert_eq!(result.count_ones(), a.len() - both(|a, b| a && !b).count_ones());
    }
}

#[test]
fn higher_dimensions() {
    let grid = BitGrid::from_fn([3, 4, 70], |[z, y, x]| (z + y + x) % 9 == 0);
    let expected: Vec<_> = (0..3)
        .flat_map(|z| (0..4).flat_map(move |y| (0..70).map(move |x| [z, y, x])))
        .filter(|at| at.iter().sum::<usize>() % 9 == 0)
        .collect();
    assert_eq!(grid.iter_ones().collect::<Vec<_>>(), expected);
    assert_eq!(grid.row_count(), 12);
    assert_eq!(grid.get([3, 0, 0]), None);

    let mut line = BitGrid::new([10]);
    line.fill(true);
    line.set([3], false);
    assert_eq!(line.count_ones(), 9);
    assert_eq!(format!("{line:?}"), "BitGrid [10]\n###.######");
    assert!(BitGrid::new([0, 5]).is_empty());
}

#[test]
#[should_panic(expected = "shapes differ")]
fn shapes_must_match() {
    // Both need the same number of words, so only the shape check can catch this.
    let _ = BitGrid::new([2, 3]).intersects(&BitGrid::new([2, 4]));
}

#[test]
#[should_panic(expected = "fits in usize")]
fn huge_shapes_are_rejected() {
    let _ = BitGrid::new([usize::MAX, 2]);
}
