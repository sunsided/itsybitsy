//! The portable binary interchange format.
//!
//! [`BitOps::to_bytes`] and the `to_bytes` methods of
//! [`BitGrid`] and [`SparseBitSet`](crate::SparseBitSet) produce the same bytes on every
//! target. `docs/format.md` in the repository specifies the layout.
//!
//! Decoding treats its input as untrusted. It checks all sizes against the bytes that are
//! present before it allocates, and it accepts only well-formed input.
//!
//! ```
//! use itsybitsy::{BitVec, bitvec, format::DecodeError, prelude::*};
//!
//! let bytes = bitvec![1, 0, 1].to_bytes();
//! assert_eq!(bytes, b"ITSY\x01\x01\0\0\x03\0\0\0\0\0\0\0\x05");
//! assert_eq!(BitVec::from_bytes(&bytes), Ok(bitvec![1, 0, 1]));
//! assert_eq!(BitVec::from_bytes(&bytes[..16]), Err(DecodeError::Length));
//! ```

mod sparse;

use alloc::vec::Vec;
use core::fmt;

use crate::boxed::BitBox;
use crate::effects::BitOpsMut;
use crate::grid::BitGrid;
use crate::ops::BitOps;
use crate::order::Lsb0;
use crate::set::BitSet;
use crate::source::BitSource;
use crate::vec::BitVec;
use crate::view::{BitView, ViewBits};

/// First bytes of every encoding.
const MAGIC: [u8; 4] = *b"ITSY";

/// Version of the format that this crate reads and writes.
const VERSION: u8 = 1;

/// What an encoding contains.
#[derive(Clone, Copy)]
enum Kind {
    /// A plain sequence of bits.
    Dense = 1,
    /// A [`BitGrid`].
    Grid = 2,
    /// A [`SparseBitSet`](crate::SparseBitSet).
    Sparse = 3,
}

/// Why bytes could not be decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DecodeError {
    /// The bytes do not start with the magic number of the format.
    Magic,
    /// The format version is not supported.
    Version(u8),
    /// The bytes contain another kind of structure than requested.
    Kind(u8),
    /// The number of bytes does not match the encoded sizes, or a size does not fit in
    /// memory.
    Length,
    /// The capacity or shape differs from what the target type can hold.
    Shape,
    /// Reserved or unused bits are not zero.
    Reserved,
    /// Chunks or members of a sparse set are out of order, empty, or miscounted.
    Members,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Magic => f.write_str("not an itsybitsy encoding"),
            Self::Version(version) => write!(f, "unsupported format version {version}"),
            Self::Kind(kind) => write!(f, "unexpected kind of structure {kind}"),
            Self::Length => f.write_str("the number of bytes does not match the encoded sizes"),
            Self::Shape => f.write_str("the capacity or shape does not match the target type"),
            Self::Reserved => f.write_str("reserved or unused bits are not zero"),
            Self::Members => f.write_str("the members of the sparse set are malformed"),
        }
    }
}

impl core::error::Error for DecodeError {}

/// Writes the header.
fn write_header(bytes: &mut Vec<u8>, kind: Kind, length: usize) {
    bytes.extend(MAGIC);
    bytes.extend([VERSION, kind as u8, 0, 0]);
    bytes.extend((length as u64).to_le_bytes());
}

/// Appends the packed bits of `source`.
fn write_bits<S: BitSource>(bytes: &mut Vec<u8>, source: S) {
    let len = source.bit_len();
    let start = bytes.len();
    bytes.resize(start + len.div_ceil(8), 0);

    bytes[start..]
        .view_bits_mut::<Lsb0>()
        .slice(..len)
        .assign(source);
}

/// Takes pieces from the front of the input.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    /// Checks the header and returns the length field with a reader for the rest.
    fn new(bytes: &'a [u8], kind: Kind) -> Result<(usize, Self), DecodeError> {
        let mut reader = Self(bytes);

        if reader.array()? != MAGIC {
            return Err(DecodeError::Magic);
        }

        let [version, found] = reader.array()?;

        if version != VERSION {
            return Err(DecodeError::Version(version));
        }

        if found != kind as u8 {
            return Err(DecodeError::Kind(found));
        }

        if reader.array()? != [0, 0] {
            return Err(DecodeError::Reserved);
        }

        Ok((reader.size()?, reader))
    }

    /// Takes `count` bytes.
    fn take(&mut self, count: usize) -> Result<&'a [u8], DecodeError> {
        let (taken, rest) = self.0.split_at_checked(count).ok_or(DecodeError::Length)?;
        self.0 = rest;

        Ok(taken)
    }

    /// Takes a fixed number of bytes.
    fn array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let (taken, rest) = self.0.split_first_chunk().ok_or(DecodeError::Length)?;
        self.0 = rest;

        Ok(*taken)
    }

    /// Takes a 64-bit size that must fit in `usize`.
    fn size(&mut self) -> Result<usize, DecodeError> {
        usize::try_from(u64::from_le_bytes(self.array()?)).map_err(|_| DecodeError::Length)
    }

    /// Takes `len` packed bits and checks the padding.
    fn bits(&mut self, len: usize) -> Result<BitView<'a, u8, Lsb0>, DecodeError> {
        let (bits, padding) = self
            .take(len.div_ceil(8))?
            .view_bits::<Lsb0>()
            .split_at(len);

        if padding.any() {
            return Err(DecodeError::Reserved);
        }

        Ok(bits)
    }

    /// Checks that nothing is left.
    fn finish(self) -> Result<(), DecodeError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(DecodeError::Length)
        }
    }
}

/// Encodes a plain sequence.
pub(crate) fn encode_dense<S: BitSource>(source: S) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(16 + source.bit_len().div_ceil(8));
    write_header(&mut bytes, Kind::Dense, source.bit_len());
    write_bits(&mut bytes, source);

    bytes
}

/// Validates a plain sequence and borrows its bits.
fn decode_dense(bytes: &[u8]) -> Result<BitView<'_, u8, Lsb0>, DecodeError> {
    let (len, mut reader) = Reader::new(bytes, Kind::Dense)?;
    let bits = reader.bits(len)?;
    reader.finish()?;

    Ok(bits)
}

impl BitVec {
    /// Decodes the output of [`BitOps::to_bytes`].
    ///
    /// # Errors
    ///
    /// Returns a [`DecodeError`] if the bytes are not a well-formed dense encoding.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, DecodeError> {
        decode_dense(bytes).map(Self::from_source)
    }
}

impl BitBox {
    /// Decodes the output of [`BitOps::to_bytes`]; the length becomes the capacity.
    ///
    /// # Errors
    ///
    /// Returns a [`DecodeError`] if the bytes are not a well-formed dense encoding.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, DecodeError> {
        decode_dense(bytes).map(Self::from_source)
    }
}

impl<const BITS: usize, const WORDS: usize> BitSet<BITS, WORDS> {
    /// Decodes the output of [`BitOps::to_bytes`].
    ///
    /// # Errors
    ///
    /// Returns [`DecodeError::Shape`] if the length is not `BITS`, or another
    /// [`DecodeError`] if the bytes are not a well-formed dense encoding.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, DecodeError> {
        let bits = decode_dense(bytes)?;

        if bits.len() == BITS {
            Ok(Self::from_source(bits))
        } else {
            Err(DecodeError::Shape)
        }
    }
}

impl<const D: usize> BitGrid<D> {
    /// Encodes the grid in the [interchange format](crate::format).
    ///
    /// # Panics
    ///
    /// Panics if `D` does not fit in 32 bits.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        write_header(&mut bytes, Kind::Grid, self.len());
        let dimensions = u32::try_from(D).expect("the number of dimensions fits in u32");
        bytes.extend(dimensions.to_le_bytes());

        for extent in self.shape() {
            bytes.extend((extent as u64).to_le_bytes());
        }

        for row in self.rows().take(self.stored_rows()) {
            write_bits(&mut bytes, row);
        }

        bytes
    }

    /// Decodes the output of [`to_bytes`](Self::to_bytes).
    ///
    /// # Errors
    ///
    /// Returns [`DecodeError::Shape`] if the grid does not have `D` dimensions or if its
    /// extents contradict its length, or another [`DecodeError`] if the bytes are malformed.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, DecodeError> {
        let (len, mut reader) = Reader::new(bytes, Kind::Grid)?;
        let dimensions = u32::from_le_bytes(reader.array()?);

        if usize::try_from(dimensions) != Ok(D) {
            return Err(DecodeError::Shape);
        }

        let mut shape = [0; D];

        for extent in &mut shape {
            *extent = reader.size()?;
        }

        Self::check_encoded_shape(shape, len, reader.0.len())?;
        let mut grid = Self::new(shape);

        for row in 0..grid.stored_rows() {
            let bits = reader.bits(grid.row_len())?;
            grid.row_mut_at(row).assign(bits);
        }

        reader.finish()?;

        Ok(grid)
    }

    /// Checks an untrusted shape before memory is allocated for it.
    fn check_encoded_shape(shape: [usize; D], len: usize, bytes: usize) -> Result<(), DecodeError> {
        Self::word_count(shape).ok_or(DecodeError::Length)?;

        if shape.iter().product::<usize>() != len {
            return Err(DecodeError::Shape);
        }

        let rows: usize = shape[..D - 1].iter().product();
        let expected = rows.checked_mul(shape[D - 1].div_ceil(8));

        if expected == Some(bytes) {
            Ok(())
        } else {
            Err(DecodeError::Length)
        }
    }
}
