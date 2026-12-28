//! Rank and select strategies on 16 Mi random-looking bits.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use itsybitsy::{
    BitVec,
    rank::{FenwickRank, PrefixRank, RankSelect},
};

/// Number of bits.
const LEN: usize = 1 << 24;

/// Step between queries: a large odd number, so that they are spread over the memory.
const STEP: usize = 7_368_787;

/// Runs a query for ever-changing positions below `limit`.
fn queries<R>(c: &mut Criterion, name: &str, limit: usize, query: impl Fn(usize) -> R) {
    let mut position = 0;

    c.bench_function(name, |b| {
        b.iter(|| {
            position = (position + STEP) % limit;
            query(black_box(position))
        });
    });
}

/// Compares the indexes.
fn rank_and_select(c: &mut Criterion) {
    let bits: BitVec = (0..LEN)
        .map(|index| (index.wrapping_mul(0x9E37_79B9) >> 7) & 1 == 1)
        .collect();
    let ones = PrefixRank::new(&bits).count_ones();
    let prefix = PrefixRank::new(&bits);
    let blocks = RankSelect::new(&bits);
    let fenwick = FenwickRank::new(bits.clone());

    queries(c, "rank1/prefix", LEN, |position| prefix.rank1(position));
    queries(c, "rank1/hierarchical", LEN, |position| {
        blocks.rank1(position)
    });
    queries(c, "rank1/fenwick", LEN, |position| fenwick.rank1(position));
    queries(c, "select1/prefix", ones, |rank| prefix.select1(rank));
    queries(c, "select1/hierarchical", ones, |rank| blocks.select1(rank));
    queries(c, "select1/fenwick", ones, |rank| fenwick.select1(rank));
}

criterion_group!(benches, rank_and_select);
criterion_main!(benches);
