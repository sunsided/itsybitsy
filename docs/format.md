# Interchange format, version 1

The bytes are the same on every target, whatever its endianness and storage word size. All
integers are unsigned and little-endian. A decoder must reject input that breaks a rule
marked **must**, including bytes after the end.

## Header

| Offset | Size | Content |
|---:|---:|---|
| 0 | 4 | Magic `ITSY` (`49 54 53 59`) |
| 4 | 1 | Version, 1 |
| 5 | 1 | Kind: 1 dense, 2 grid, 3 sparse |
| 6 | 2 | Reserved, **must** be 0 |
| 8 | 8 | Length: number of bits (dense, grid) or number of chunks (sparse) |

## Packed bits

Bit `i` is bit `i % 8` of byte `i / 8`, where bit 0 is the least significant. `n` bits take
`ceil(n / 8)` bytes. Unused bits of the last byte **must** be 0.

## Dense

The header is followed by the packed bits. Used for bit vectors and for sets with a fixed
capacity.

## Grid

| Size | Content |
|---:|---|
| 4 | Number of dimensions `D`, at least 1 |
| 8 · `D` | Extents, slowest changing axis first |
| | Rows (runs along the last axis) in storage order, each as separate packed bits |

The product of the extents **must** equal the length in the header.

## Sparse

A set of 32-bit integers. Each chunk holds the members that share their upper 16 bits.
Chunks **must** be in strictly ascending key order and **must not** be empty.

| Size | Content |
|---:|---|
| 2 | Key: the upper 16 bits |
| 1 | Form: 0 array, 1 bitmap, 2 runs |
| 1 | Reserved, **must** be 0 |
| 4 | Count |
| | Members |

| Form | Count | Members |
|---|---|---|
| Array | 1 to 4096 members | The lower 16 bits of each member, 2 bytes each, strictly ascending |
| Bitmap | 4097 to 65536 members | 65536 packed bits, of which exactly *count* are 1 |
| Runs | 1 to 32768 runs | First and last member, 2 bytes each. First ≤ last, and a gap of at least one integer between runs |
