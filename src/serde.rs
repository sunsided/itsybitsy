//! Serialization through the [interchange format](crate::format).
//!
//! All types serialize as one byte string. Formats without byte strings, such as JSON, write
//! it as an array of numbers.

use alloc::vec::Vec;
use core::fmt;
use core::marker::PhantomData;

use serde::de::{Error, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::format::DecodeError;
use crate::{BitBox, BitGrid, BitOps, BitSet, BitVec, SparseBitSet};

/// Decodes a type from its byte string.
struct BytesVisitor<T, F> {
    /// The decoder of the type.
    decode: F,
    /// The visitor produces a `T`.
    target: PhantomData<T>,
}

impl<'de, T, F: Fn(&[u8]) -> Result<T, DecodeError>> Visitor<'de> for BytesVisitor<T, F> {
    type Value = T;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("bytes in the itsybitsy interchange format")
    }

    fn visit_bytes<E: Error>(self, bytes: &[u8]) -> Result<T, E> {
        (self.decode)(bytes).map_err(E::custom)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<T, A::Error> {
        let mut bytes = Vec::new();

        while let Some(byte) = sequence.next_element()? {
            bytes.push(byte);
        }

        self.visit_bytes(&bytes)
    }
}

/// Implements the serde traits with `to_bytes` and `from_bytes`.
macro_rules! impl_serde {
    ($([$($generics:tt)*] $type:ty;)*) => {$(
        impl<$($generics)*> Serialize for $type {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_bytes(&self.to_bytes())
            }
        }

        impl<'de, $($generics)*> Deserialize<'de> for $type {
            fn deserialize<De: Deserializer<'de>>(deserializer: De) -> Result<Self, De::Error> {
                deserializer.deserialize_bytes(BytesVisitor {
                    decode: Self::from_bytes,
                    target: PhantomData,
                })
            }
        }
    )*};
}

impl_serde! {
    [] BitVec;
    [] BitBox;
    [] SparseBitSet;
    [const D: usize] BitGrid<D>;
    [const BITS: usize, const WORDS: usize] BitSet<BITS, WORDS>;
}
