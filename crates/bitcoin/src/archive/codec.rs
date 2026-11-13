#![doc = r" Versioned bounded JSON encoding of Bitcoin archive records."]
use super::BitcoinArchiveRecord;
use serde::{Deserialize, Serialize};
use std::io::{self, Write};

#[doc = r" Current pre-release retained-input envelope version."]
pub const BITCOIN_ARCHIVE_FORMAT_VERSION: u32 = 1;
#[doc = r" Maximum encoded bytes in one retained stream record."]
pub const MAX_BITCOIN_ARCHIVE_RECORD_BYTES: usize = 4 * 1024 * 1024;

#[doc = r" Failure to encode or read a bounded current-format record."]
#[derive(Debug, thiserror::Error)]
pub enum BitcoinArchiveCodecError {
    #[doc = r" The complete encoded record exceeds the configured byte bound."]
    #[error("Bitcoin archive record exceeds byte limit {maximum}")]
    LimitExceeded {
        #[doc = r" Configured nonzero maximum."]
        maximum: usize,
    },
    #[doc = r" Unsupported retained-input format."]
    #[error("unsupported Bitcoin archive format {0}")]
    UnsupportedVersion(u32),
    #[doc = r" Invalid JSON or record shape."]
    #[error("invalid Bitcoin archive record: {0}")]
    Encoding(#[from] serde_json::Error),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    version: u32,
    record: T,
}

#[doc = r" Encodes a record in one bounded JSON write."]
#[doc = r""]
#[doc = r" Retained byte strings and 32-byte digests are lowercase hexadecimal."]
#[doc = r" # Errors"]
#[doc = r" Returns a size-limit or JSON encoding error."]
pub fn encode_bitcoin_archive_record(
    record: &BitcoinArchiveRecord,
    max_bytes: usize,
) -> Result<Vec<u8>, BitcoinArchiveCodecError> {
    let envelope = Envelope {
        version: BITCOIN_ARCHIVE_FORMAT_VERSION,
        record,
    };
    match encode_json_bounded(&envelope, max_bytes) {
        Ok(bytes) => Ok(bytes),
        Err(error) if error.is_io() => {
            Err(BitcoinArchiveCodecError::LimitExceeded { maximum: max_bytes })
        }
        Err(error) => Err(BitcoinArchiveCodecError::Encoding(error)),
    }
}

#[doc = r" Serializes JSON once, stopping when the encoded bytes would pass `maximum`."]
#[doc = r""]
#[doc = r" A zero maximum is a limit failure. The returned error is an I/O error when the"]
#[doc = r" bound is exceeded and a JSON error when the value cannot be serialized."]
#[doc = r" # Errors"]
#[doc = r" Returns the serializer error, including the bound failure as an I/O error."]
pub fn encode_json_bounded(
    value: &impl Serialize,
    maximum: usize,
) -> Result<Vec<u8>, serde_json::Error> {
    if maximum == 0 {
        return Err(serde_json::Error::io(io::Error::other(
            "encoding exceeds byte bound",
        )));
    }
    let mut writer = BoundedJson {
        bytes: Vec::new(),
        maximum,
    };
    serde_json::to_writer(&mut writer, value)?;
    Ok(writer.bytes)
}

struct BoundedJson {
    bytes: Vec<u8>,
    maximum: usize,
}

impl Write for BoundedJson {
    fn write(&mut self, chunk: &[u8]) -> io::Result<usize> {
        let next = self
            .bytes
            .len()
            .checked_add(chunk.len())
            .ok_or_else(|| io::Error::other("encoding length overflow"))?;
        if next > self.maximum {
            return Err(io::Error::other("encoding exceeds byte bound"));
        }
        self.bytes.extend_from_slice(chunk);
        Ok(chunk.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[doc = r" Decodes one bounded record, preserving payload bytes even when their metadata is invalid."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects zero/exceeded byte limits, unsupported formats, and malformed envelopes."]
pub fn decode_bitcoin_archive_record(
    bytes: &[u8],
    max_bytes: usize,
) -> Result<BitcoinArchiveRecord, BitcoinArchiveCodecError> {
    if max_bytes == 0 || bytes.len() > max_bytes {
        return Err(BitcoinArchiveCodecError::LimitExceeded { maximum: max_bytes });
    }
    let envelope: Envelope<BitcoinArchiveRecord> = serde_json::from_slice(bytes)?;
    if envelope.version != BITCOIN_ARCHIVE_FORMAT_VERSION {
        return Err(BitcoinArchiveCodecError::UnsupportedVersion(
            envelope.version,
        ));
    }
    Ok(envelope.record)
}


pub(super) mod connection_id {
    use clams_ledger::ConnectionId;
    use serde::{Deserialize, Deserializer, Serializer, de::Error as _};
    pub(crate) fn serialize<S: Serializer>(
        value: &ConnectionId,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_str(value)
    }
    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<ConnectionId, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(D::Error::custom)
    }
}
