# itsybitsy

[![crates.io](https://img.shields.io/crates/v/itsybitsy.svg)](https://crates.io/crates/itsybitsy)
[![docs.rs](https://img.shields.io/docsrs/itsybitsy)](https://docs.rs/itsybitsy)
[![CI](https://github.com/sunsided/itsybitsy/actions/workflows/ci.yml/badge.svg)](https://github.com/sunsided/itsybitsy/actions/workflows/ci.yml)
[![codecov](https://codecov.io/gh/sunsided/itsybitsy/graph/badge.svg)](https://codecov.io/gh/sunsided/itsybitsy)
[![MSRV](https://img.shields.io/crates/msrv/itsybitsy)](https://crates.io/crates/itsybitsy)
[![License](https://img.shields.io/crates/l/itsybitsy)](https://github.com/sunsided/itsybitsy#license)

Bit computation and bit addressing for Rust. `no_std`, no mandatory dependencies.

- **Fused operations.** Intersection counts, Hamming distances, subset tests and state
  transitions in one pass, without temporary memory.
- **Lazy expressions.** `((&a & &b) | (&c & !&d)).count_ones()` runs as a single loop.
- **Bit addressing.** Views and packed integers at any bit offset of `u8` to `u64` memory, in
  either bit order.
- **Rank and select** with three index structures, one of them updatable.
- **More shapes.** Grids with morphology, compressed sparse sets, Bloom filters, atomic
  sets, registers.
- **A stable binary format** that is the same on every target.

## Usage

The crate is not on crates.io yet. Until then, depend on the repository:

```toml
[dependencies]
itsybitsy = { git = "https://github.com/sunsided/itsybitsy" }
```

```rust
use itsybitsy::{BitSet, Msb0, bitset, prelude::*};

// Sets of a fixed size, also in constants.
const REQUIRED: BitSet![128] = bitset![128; 3, 64];

let mut state: BitSet![128] = bitset![128; 3, 64, 100];
assert!(state.contains_all(&REQUIRED));

// Apply an action and learn what changed.
let changes = state.apply_delta(&bitset![128; 5], &bitset![128; 64, 99]);
assert!(changes.iter_ones().eq([5, 64]));

// Fields of a network packet.
let packet = [0x45_u8, 0x00, 0x1C, 0x46];
assert_eq!(packet.view_bits::<Msb0>().slice(4..8).load_be::<u8>(), 5);
```

Runnable examples: `cargo run --example planning`, `protocol`, `morphology`.

## Measurements

Median times on an Intel i7-13700H (AVX2) with Rust 1.100, from short Criterion runs. Expect
some noise. Reproduce them with `task bench`.

| Operation | Bits | itsybitsy | fixedbitset 0.5 | bitvec 1.1 |
|---|---:|---:|---:|---:|
| Count ones | 128 | 3.5 ns | **2.6 ns** | 4.2 ns |
| | 64 Ki | **189 ns** | 511 ns | 504 ns |
| | 16 Mi | **49 µs** | 134 µs | 136 µs |
| Intersection count | 128 | 3.9 ns | **2.9 ns** | 35 ns ¹ |
| | 64 Ki | **222 ns** | 610 ns | 11 µs ¹ |
| Subset test, complete scan | 64 Ki | **129 ns** | 188 ns | |
| | 16 Mi | 51 µs | **46 µs** | |
| Add and delete effects | 128 | 3.6 ns | **3.5 ns** | |
| | 64 Ki | **180 ns** | 247 ns ² | |
| Iterate ones, half set | 64 Ki | 18.8 µs | **17.7 µs** | 204 µs |
| Iterate ones, 1 of 256 set | 64 Ki | 792 ns | **503 ns** | 1.9 µs |
| `(a & b) \| (c & !d)`, count | 64 Ki | **289 ns** | | 32 µs ¹ |
| | 16 Mi | **101 µs** | | 8.6 ms ¹ |
| Copy to another bit offset | 64 Ki | **1.1 µs** | | 8.8 µs |

¹ No direct API: clones an operand and counts the result. ² Two calls.

The same expression with temporary vectors of this crate takes 879 ns at 64 Ki and 543 µs at
16 Mi. Set-bit iterators know their exact length in constant time. That takes one counting
pass up front, which `fixedbitset` does not make.

Rank and select on 16 Mi bits, at scattered positions:

| Index | `rank1` | `select1` | Memory |
|---|---:|---:|---:|
| `PrefixRank` | 4.5 ns | 144 ns | 100 % |
| `RankSelect` | 12 ns | 87 ns | 3 % |
| `FenwickRank` (updatable) | 19 ns | 80 ns | 13 % |

## Good to know

- Operations on sequences of different lengths panic.
- Stable Rust cannot compute a word count from a bit count inside a type, so the fixed-size
  set is written `BitSet![128]`, with a macro.
- Use `bits.slice(3..17)`, which returns a small view value. The syntax `&bits[3..17]` needs
  the experimental feature `bitslice`. Indexing must return a reference, so the position is
  hidden inside the pointer. Miri accepts that under Tree Borrows but calls it undefined
  behaviour under Stacked Borrows, and Rust has not settled on a model yet.
- The AVX-512 code path passes its tests on CI machines that support it. Its speed has not been
  measured yet.

## Features

| Feature | Default | Effect |
|---|---|---|
| `std` | yes | CPU detection at run time; enables `alloc` |
| `alloc` | yes | heap types, rank indexes, interchange format |
| `rayon` | no | parallel evaluation |
| `serde` | no | `Serialize` and `Deserialize` |
| `bitslice` | no | experimental `&bits[3..17]`, see above |

The minimum supported Rust version is 1.95.

## Verification

Unsafe code is limited to calling functions compiled for detected CPU features and to the
optional `bitslice` feature, which Miri checks under Tree Borrows only. Every
operation is compared with a naive reference, `fixedbitset` or `bitvec`. The tests also run
under Miri with both borrow models and for 32-bit and big-endian targets, Kani proves the
word primitives, and fuzzers cover the decoder and the edits of vectors and sparse sets. `task --list` shows the commands.

The binary format is specified in
[docs/format.md](https://github.com/sunsided/itsybitsy/blob/main/docs/format.md).

## License

Licensed under [EUPL-1.2](https://github.com/sunsided/itsybitsy/blob/main/LICENSE-EUPL-1.2),
[MIT](https://github.com/sunsided/itsybitsy/blob/main/LICENSE-MIT) or
[Apache-2.0](https://github.com/sunsided/itsybitsy/blob/main/LICENSE-APACHE-2.0), at your
option. The programs in `examples/` are public domain
([CC0-1.0](https://github.com/sunsided/itsybitsy/blob/main/LICENSES/CC0-1.0.txt)), so copy from
them freely.

## Contributing

See [CONTRIBUTING.md](https://github.com/sunsided/itsybitsy/blob/main/CONTRIBUTING.md). Unless
you explicitly state otherwise, any contribution intentionally submitted for inclusion in this
work by you shall be licensed as above, without any additional terms or conditions.
