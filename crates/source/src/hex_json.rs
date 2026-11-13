#![doc = r" JSON hexadecimal encoding for retained byte strings."]
#![doc = r""]
#![doc = r" Values are lowercase hexadecimal. Decoding accepts either case and rejects"]
#![doc = r" JSON arrays, odd lengths, and non-hexadecimal text."]
use serde::{Deserialize, Deserializer, Serializer};
use std::fmt::{self, Display, Write as _};

use crate::bytes32::decode_hex_vec;

const HEX_CHUNK_BYTES: usize = 128;

#[doc = r" Serializes raw bytes as a hexadecimal string."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the serializer's error."]
pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
    encode_text(bytes, serializer)
}

#[doc = r" Deserializes a hexadecimal string into raw bytes."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error when the JSON value is not an even-length hexadecimal string."]
pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
    decode_text(&String::deserialize(deserializer)?)
}

#[doc = r" JSON hexadecimal encoding for an optional byte string."]
pub mod option {
    use super::{decode_text, encode_text};
    use serde::{Deserialize, Deserializer, Serializer};

    #[doc = r" Serializes present bytes as hexadecimal and absence as null."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the serializer's error."]
    pub fn serialize<S: Serializer>(
        bytes: &Option<Vec<u8>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match bytes {
            Some(bytes) => encode_text(bytes, serializer),
            None => serializer.serialize_none(),
        }
    }

    #[doc = r" Deserializes null or a hexadecimal string."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error when a present value is not an even-length hexadecimal string."]
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Vec<u8>>, D::Error> {
        Option::<String>::deserialize(deserializer)?
            .map(|text| decode_text(&text))
            .transpose()
    }
}

fn encode_text<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(&Hex(bytes))
}

struct Hex<'a>(&'a [u8]);

impl Display for Hex<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let mut encoded = [0_u8; HEX_CHUNK_BYTES * 2];
        for chunk in self.0.chunks(HEX_CHUNK_BYTES) {
            let (pairs, _) = encoded.as_chunks_mut::<2>();
            for (byte, pair) in chunk.iter().zip(pairs.iter_mut()) {
                let high = DIGITS
                    .get(usize::from(byte >> 4))
                    .copied()
                    .ok_or(fmt::Error)?;
                let low = DIGITS
                    .get(usize::from(byte & 0x0f))
                    .copied()
                    .ok_or(fmt::Error)?;
                pair.copy_from_slice(&[high, low]);
            }
            let length = chunk.len().checked_mul(2).ok_or(fmt::Error)?;
            let bytes = encoded.get(..length).ok_or(fmt::Error)?;
            match std::str::from_utf8(bytes) {
                Ok(text) => formatter.write_str(text)?,
                Err(error) => {
                    let prefix = bytes.get(..error.valid_up_to()).ok_or(fmt::Error)?;
                    for byte in prefix {
                        formatter.write_char(char::from(*byte))?;
                    }
                    return Err(fmt::Error);
                }
            }
        }
        Ok(())
    }
}

fn decode_text<E: serde::de::Error>(text: &str) -> Result<Vec<u8>, E> {
    decode_hex_vec(text).ok_or_else(|| E::custom("invalid hexadecimal bytes"))
}

