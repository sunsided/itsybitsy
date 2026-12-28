//! Dense operations compared with `bitvec` and `fixedbitset`.
//!
//! Every group runs at 128 bits (a planning state), 1 Ki, 64 Ki (L1 cache) and 16 Mi (memory).

use std::hint::black_box;

use bitvec::order::Lsb0;
use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use fixedbitset::FixedBitSet;
use itsybitsy::{BitVec, prelude::*};

/// Sizes in bits.
const SIZES: [usize; 4] = [128, 1 << 10, 1 << 16, 1 << 24];

/// The same bits in all three libraries.
struct Sample {
    /// This crate.
    ours: BitVec,
    /// `bitvec`.
    bitvec: bitvec::vec::BitVec<u64, Lsb0>,
    /// `fixedbitset`.
    fixed: FixedBitSet,
}

/// Builds `len` reproducible bits of which about one in `sparsity` is set.
fn sample(len: usize, sparsity: u64, seed: u64) -> Sample {
    let mut state = seed;
    let bits: Vec<bool> = (0..len)
        .map(|_| {
            // SplitMix64, to avoid a dependency for test data.
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut mixed = (state ^ (state >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);

            (mixed ^ (mixed >> 31)).is_multiple_of(sparsity)
        })
        .collect();
    let mut fixed = FixedBitSet::with_capacity(len);
    fixed.extend((0..len).filter(|&index| bits[index]));

    Sample {
        ours: bits.iter().copied().collect(),
        bitvec: bits.iter().copied().collect(),
        fixed,
    }
}

/// Population count of one sequence.
fn count(c: &mut Criterion) {
    let mut group = c.benchmark_group("count_ones");

    for len in SIZES {
        let s = sample(len, 2, 1);
        group.throughput(Throughput::Bytes(len as u64 / 8));
        group.bench_function(BenchmarkId::new("itsybitsy", len), |b| {
            b.iter(|| black_box(&s.ours).count_ones());
        });
        group.bench_function(BenchmarkId::new("bitvec", len), |b| {
            b.iter(|| black_box(&s.bitvec).count_ones());
        });
        group.bench_function(BenchmarkId::new("fixedbitset", len), |b| {
            b.iter(|| black_box(&s.fixed).count_ones(..));
        });
    }

    group.finish();
}

/// Cardinality of an intersection, without and with a temporary.
fn intersection_count(c: &mut Criterion) {
    let mut group = c.benchmark_group("intersection_count");

    for len in SIZES {
        let (x, y) = (sample(len, 2, 1), sample(len, 2, 2));
        group.throughput(Throughput::Bytes(len as u64 / 4));
        group.bench_function(BenchmarkId::new("itsybitsy", len), |b| {
            b.iter(|| black_box(&x.ours).intersection_count(black_box(&y.ours)));
        });
        group.bench_function(BenchmarkId::new("bitvec", len), |b| {
            b.iter(|| (black_box(&x.bitvec).clone() & black_box(&y.bitvec)).count_ones());
        });
        group.bench_function(BenchmarkId::new("fixedbitset", len), |b| {
            b.iter(|| black_box(&x.fixed).intersection_count(black_box(&y.fixed)));
        });
    }

    group.finish();
}

/// Subset test that has to look at everything.
fn subset(c: &mut Criterion) {
    let mut group = c.benchmark_group("is_subset_of");

    for len in SIZES {
        let x = sample(len, 2, 1);
        group.throughput(Throughput::Bytes(len as u64 / 4));
        group.bench_function(BenchmarkId::new("itsybitsy", len), |b| {
            b.iter(|| black_box(&x.ours).is_subset_of(black_box(&x.ours)));
        });
        group.bench_function(BenchmarkId::new("fixedbitset", len), |b| {
            b.iter(|| black_box(&x.fixed).is_subset(black_box(&x.fixed)));
        });
    }

    group.finish();
}

/// Iteration over set bits at three densities.
fn iterate(c: &mut Criterion) {
    let mut group = c.benchmark_group("iter_ones");

    for (len, sparsity) in [(1 << 7, 8), (1 << 16, 2), (1 << 16, 16), (1 << 16, 256)] {
        let s = sample(len, sparsity, 1);
        let id = format!("{len}/1:{sparsity}");
        group.throughput(Throughput::Elements(s.ours.count_ones() as u64));
        group.bench_function(BenchmarkId::new("itsybitsy", &id), |b| {
            b.iter(|| visit(black_box(&s.ours).iter_ones()));
        });
        group.bench_function(BenchmarkId::new("bitvec", &id), |b| {
            b.iter(|| visit(black_box(&s.bitvec).iter_ones()));
        });
        group.bench_function(BenchmarkId::new("fixedbitset", &id), |b| {
            b.iter(|| visit(black_box(&s.fixed).ones()));
        });
    }

    group.finish();
}

/// Consumes positions with a `for` loop, as most callers do.
fn visit(positions: impl Iterator<Item = usize>) -> usize {
    let mut sum = 0;

    for position in positions {
        sum ^= position;
    }

    sum
}

/// `((a & b) | (c & !d)).count_ones()`, fused and with temporaries.
fn expression(c: &mut Criterion) {
    let mut group = c.benchmark_group("expression");

    for len in SIZES {
        let samples = [1, 2, 3, 4].map(|seed| sample(len, 2, seed));
        let ours = samples.each_ref().map(|sample| &sample.ours);
        let bitvec = samples.each_ref().map(|sample| &sample.bitvec);
        group.throughput(Throughput::Bytes(len as u64 / 2));
        group.bench_function(BenchmarkId::new("fused", len), |b| {
            b.iter(|| {
                let bits = black_box(ours);
                ((bits[0] & bits[1]) | (bits[2] & !bits[3])).count_ones()
            });
        });
        group.bench_function(BenchmarkId::new("temporaries", len), |b| {
            b.iter(|| {
                let bits = black_box(ours);
                let left = (bits[0] & bits[1]).to_bitvec();
                let right = (bits[2] & !bits[3]).to_bitvec();
                (&left | &right).to_bitvec().count_ones()
            });
        });
        group.bench_function(BenchmarkId::new("bitvec", len), |b| {
            b.iter(|| {
                let bits = black_box(bitvec);
                ((bits[0].clone() & bits[1]) | (!bits[3].clone() & bits[2])).count_ones()
            });
        });
    }

    group.finish();
}

/// State transition with add and delete effects.
fn effects(c: &mut Criterion) {
    let mut group = c.benchmark_group("apply_effects");

    for len in SIZES {
        let (mut state, adds, deletes) =
            (sample(len, 2, 1), sample(len, 16, 2), sample(len, 16, 3));
        group.throughput(Throughput::Bytes(len as u64 * 3 / 8));
        group.bench_function(BenchmarkId::new("itsybitsy", len), |b| {
            b.iter(|| {
                state
                    .ours
                    .apply_effects(black_box(&adds.ours), black_box(&deletes.ours));
            });
        });
        group.bench_function(BenchmarkId::new("fixedbitset", len), |b| {
            b.iter(|| {
                state.fixed.difference_with(black_box(&deletes.fixed));
                state.fixed.union_with(black_box(&adds.fixed));
            });
        });
    }

    group.finish();
}

/// State transition that also reports the changed bits.
fn delta(c: &mut Criterion) {
    let mut group = c.benchmark_group("apply_delta");

    for len in SIZES {
        let (mut state, adds, deletes) =
            (sample(len, 2, 1), sample(len, 16, 2), sample(len, 16, 3));
        let mut changes = sample(len, 2, 4);
        group.throughput(Throughput::Bytes(len as u64 / 2));
        group.bench_function(BenchmarkId::new("itsybitsy", len), |b| {
            b.iter(|| {
                state.ours.apply_delta_into(
                    black_box(&adds.ours),
                    black_box(&deletes.ours),
                    &mut changes.ours,
                );
            });
        });
        group.bench_function(BenchmarkId::new("fixedbitset", len), |b| {
            b.iter(|| {
                changes.fixed.clone_from(&state.fixed);
                state.fixed.difference_with(black_box(&deletes.fixed));
                state.fixed.union_with(black_box(&adds.fixed));
                changes.fixed.symmetric_difference_with(&state.fixed);
            });
        });
    }

    group.finish();
}

/// Copies between different bit offsets.
fn unaligned_copy(c: &mut Criterion) {
    let mut group = c.benchmark_group("unaligned_copy");

    for len in SIZES {
        let (source, mut target) = (sample(len, 2, 1), sample(len, 2, 2));
        group.throughput(Throughput::Bytes(len as u64 / 8));
        group.bench_function(BenchmarkId::new("itsybitsy", len), |b| {
            b.iter(|| {
                let from = black_box(&source.ours).slice(5..);
                target.ours.slice_mut(..len - 5).copy_from(from);
            });
        });
        group.bench_function(BenchmarkId::new("bitvec", len), |b| {
            b.iter(|| {
                let from = &black_box(&source.bitvec)[5..];
                target.bitvec[..len - 5].copy_from_bitslice(from);
            });
        });
    }

    group.finish();
}

criterion_group!(
    benches,
    count,
    intersection_count,
    subset,
    iterate,
    expression,
    effects,
    delta,
    unaligned_copy
);
criterion_main!(benches);
