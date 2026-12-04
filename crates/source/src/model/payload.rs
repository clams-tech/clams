#![doc = "Source version, ordering and record encoding of payloads."]
use serde::{Deserialize, Serialize};

use super::SourceProtocol;

#[doc = r" Source schema and record-codec identity."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceVersion {
    #[doc = r" Protocol family."]
    pub protocol: SourceProtocol,
    #[doc = r" Source API version or compatibility label."]
    pub api: String,
    #[doc = r" Encoding layout version owned by this crate."]
    pub record: u32,
}

#[doc = r" Source-defined ordering evidence."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value")]
pub enum SourceOrdering {
    #[doc = r" A source-defined monotonically increasing integer."]
    Monotonic(u64),
}

#[doc = r" Original record byte encoding."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordEncoding {
    #[doc = r" UTF-8 JSON bytes exactly as received."]
    Json,
    #[doc = r" Protocol Buffer wire bytes exactly as received."]
    Protobuf,
    #[doc = r" UTF-8 CSV bytes exactly as received."]
    Csv,
    #[doc = r" Full Bitcoin consensus transaction bytes, including witness data."]
    BitcoinConsensus,
    #[doc = r" Uninterpreted original bytes; their request context selects any decoder."]
    OpaqueBytes,
}

impl RecordEncoding {
    #[doc = r" Returns the stable snake-case label."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Protobuf => "protobuf",
            Self::Csv => "csv",
            Self::BitcoinConsensus => "bitcoin_consensus",
            Self::OpaqueBytes => "opaque_bytes",
        }
    }

    #[doc = r" Returns the uniform 1-byte storage framing tag for this encoding."]
    #[must_use]
    pub const fn tag(self) -> u8 {
        match self {
            Self::Json => 0x01,
            Self::Protobuf => 0x02,
            Self::Csv => 0x03,
            Self::BitcoinConsensus => 0x04,
            Self::OpaqueBytes => 0x05,
        }
    }

    #[doc = r" Decodes a 1-byte storage framing tag into its record encoding."]
    #[must_use]
    pub const fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            0x01 => Some(Self::Json),
            0x02 => Some(Self::Protobuf),
            0x03 => Some(Self::Csv),
            0x04 => Some(Self::BitcoinConsensus),
            0x05 => Some(Self::OpaqueBytes),
            _ => None,
        }
    }

    #[doc = r" Encodes a raw payload with this encoding's leading 1-byte framing tag."]
    #[must_use]
    pub fn encode_tagged(self, payload: &[u8]) -> Vec<u8> {
        let mut tagged = Vec::with_capacity(payload.len().saturating_add(1));
        tagged.push(self.tag());
        tagged.extend_from_slice(payload);
        tagged
    }

    #[doc = r" Splits a 1-byte tagged record blob into its encoding and raw payload."]
    #[must_use]
    pub fn decode_tagged(bytes: &[u8]) -> Option<(Self, &[u8])> {
        let (&tag, payload) = bytes.split_first()?;
        Self::from_tag(tag).map(|encoding| (encoding, payload))
    }
}

#[doc = r" Original source bytes retained for future replay."]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginalPayload {
    #[doc = r" Original bytes, retained in JSON as lowercase hexadecimal."]
    #[serde(with = "crate::hex_json")]
    pub bytes: Vec<u8>,
    #[doc = r" Original record encoding."]
    pub encoding: RecordEncoding,
    #[doc = r" Validated byte count."]
    pub length: u64,
}

impl std::fmt::Debug for OriginalPayload {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("OriginalPayload")
            .field("encoding", &self.encoding)
            .field("length", &self.length)
            .finish_non_exhaustive()
    }
}

impl OriginalPayload {
    #[doc = r" Captures bytes and records their length."]
    #[must_use]
    pub fn new(bytes: Vec<u8>, encoding: RecordEncoding) -> Self {
        let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        Self {
            bytes,
            encoding,
            length,
        }
    }
}
