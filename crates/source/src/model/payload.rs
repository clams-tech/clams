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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value")]
pub enum SourceOrdering {
    #[doc = r" A source-defined monotonically increasing integer."]
    Monotonic(u64),
}

#[doc = r" Original record byte encoding."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordEncoding {
    #[doc = r" UTF-8 JSON bytes exactly as received."]
    Json,
    #[doc = r" Protocol Buffer wire bytes exactly as received."]
    Protobuf,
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
            Self::BitcoinConsensus => "bitcoin_consensus",
            Self::OpaqueBytes => "opaque_bytes",
        }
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
