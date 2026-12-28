//! Encoding of sparse sets.

use alloc::vec::Vec;

use super::{DecodeError, Kind, Reader, write_bits, write_header};
use crate::boxed::BitBox;
use crate::ops::BitOps;
use crate::sparse::{ARRAY_MAX, CHUNK_BITS, Chunk, Container, Run, SparseBitSet};

/// Form byte of a sorted array.
const ARRAY: u8 = 0;

/// Form byte of a bitmap.
const BITMAP: u8 = 1;

/// Form byte of a list of runs.
const RUNS: u8 = 2;

/// Appends one chunk.
fn write_chunk(bytes: &mut Vec<u8>, chunk: &Chunk) {
    let (form, count) = match &chunk.members {
        Container::Array(members) => (ARRAY, members.len()),
        Container::Bitmap { count, .. } => (BITMAP, *count),
        Container::Runs(runs) => (RUNS, runs.len()),
    };
    let count = u32::try_from(count).expect("a chunk has at most 65536 members");
    bytes.extend(chunk.key.to_le_bytes());
    bytes.extend([form, 0]);
    bytes.extend(count.to_le_bytes());

    match &chunk.members {
        Container::Array(members) => {
            bytes.extend(members.iter().flat_map(|member| member.to_le_bytes()));
        }
        Container::Bitmap { bits, .. } => write_bits(bytes, bits),
        Container::Runs(runs) => {
            let ends = runs.iter().flat_map(|run| [run.first, run.last]);
            bytes.extend(ends.flat_map(u16::to_le_bytes));
        }
    }
}

/// Reads one chunk and checks its invariants.
fn read_chunk(reader: &mut Reader<'_>) -> Result<Chunk, DecodeError> {
    let key = u16::from_le_bytes(reader.array()?);
    let [form, reserved] = reader.array()?;
    let count = u32::from_le_bytes(reader.array()?);
    let count = usize::try_from(count).map_err(|_| DecodeError::Members)?;

    if reserved != 0 {
        return Err(DecodeError::Reserved);
    }

    let members = match form {
        ARRAY => read_array(reader, count),
        BITMAP => read_bitmap(reader, count),
        RUNS => read_runs(reader, count),
        _ => Err(DecodeError::Members),
    }?;

    Ok(Chunk { key, members })
}

/// Takes `count` 16-bit integers.
fn read_integers(reader: &mut Reader<'_>, count: usize) -> Result<Vec<u16>, DecodeError> {
    let size = count.checked_mul(2).ok_or(DecodeError::Length)?;
    let (pairs, _) = reader.take(size)?.as_chunks();

    Ok(pairs.iter().map(|&pair| u16::from_le_bytes(pair)).collect())
}

/// Reads a sorted array.
fn read_array(reader: &mut Reader<'_>, count: usize) -> Result<Container, DecodeError> {
    if !(1..=ARRAY_MAX).contains(&count) {
        return Err(DecodeError::Members);
    }

    let members = read_integers(reader, count)?;

    if members.is_sorted_by(|left, right| left < right) {
        Ok(Container::Array(members))
    } else {
        Err(DecodeError::Members)
    }
}

/// Reads a bitmap.
fn read_bitmap(reader: &mut Reader<'_>, count: usize) -> Result<Container, DecodeError> {
    let bits = reader.bits(CHUNK_BITS)?;

    if count <= ARRAY_MAX || bits.count_ones() != count {
        return Err(DecodeError::Members);
    }

    Ok(Container::Bitmap {
        bits: BitBox::from_source(bits),
        count,
    })
}

/// Reads a list of runs.
fn read_runs(reader: &mut Reader<'_>, count: usize) -> Result<Container, DecodeError> {
    if !(1..=CHUNK_BITS / 2).contains(&count) {
        return Err(DecodeError::Members);
    }

    let ends = read_integers(reader, count.checked_mul(2).ok_or(DecodeError::Length)?)?;
    let (pairs, _) = ends.as_chunks();
    let runs: Vec<Run> = pairs
        .iter()
        .map(|&[first, last]| Run { first, last })
        .collect();
    let separate = |left: &Run, right: &Run| {
        let next = left.last.checked_add(1);
        next.is_some_and(|next| right.first > next)
    };

    if runs.iter().all(|run| run.first <= run.last) && runs.is_sorted_by(separate) {
        Ok(Container::Runs(runs))
    } else {
        Err(DecodeError::Members)
    }
}

impl SparseBitSet {
    /// Encodes the set in the [interchange format](crate::format).
    ///
    /// Each chunk keeps its current form; call [`optimize`](Self::optimize) first for the
    /// smallest encoding.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        write_header(&mut bytes, Kind::Sparse, self.chunks().len());

        for chunk in self.chunks() {
            write_chunk(&mut bytes, chunk);
        }

        bytes
    }

    /// Decodes the output of [`to_bytes`](Self::to_bytes).
    ///
    /// # Errors
    ///
    /// Returns a [`DecodeError`] if the bytes are not a well-formed sparse encoding.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, DecodeError> {
        let (count, mut reader) = Reader::new(bytes, Kind::Sparse)?;
        // Grows with the chunks that are really there: `count` is not trusted.
        let mut chunks: Vec<Chunk> = Vec::new();

        for _ in 0..count {
            let chunk = read_chunk(&mut reader)?;

            if chunks.last().is_some_and(|last| last.key >= chunk.key) {
                return Err(DecodeError::Members);
            }

            chunks.push(chunk);
        }

        reader.finish()?;

        Ok(Self::from_chunks(chunks))
    }
}
