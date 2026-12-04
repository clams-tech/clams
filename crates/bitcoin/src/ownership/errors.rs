#![doc = r" Errors."]

use super::SourceId;
use bitcoin::Network;
use clams_ledger::ConnectionId;
use thiserror::Error;

#[doc = r" A validation error for ownership evidence or its resource limits."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum OwnershipError {
    #[doc = r" A claim belongs to a different Bitcoin network than the index."]
    #[error("ownership claim network {actual} differs from scope network {expected}")]
    WrongNetwork {
        #[doc = r" Network required by the index."]
        expected: Network,
        #[doc = r" Network retained by the claim."]
        actual: Network,
    },
    #[doc = r" A required text identifier is empty."]
    #[error("{field} must not be empty")]
    EmptyText {
        #[doc = r" The invalid field."]
        field: &'static str,
    },
    #[doc = r" A text identifier has leading or trailing whitespace."]
    #[error("{field} must not have leading or trailing whitespace")]
    UntrimmedText {
        #[doc = r" The invalid field."]
        field: &'static str,
    },
    #[doc = r" A text identifier contains a Unicode control character."]
    #[error("{field} must not contain control characters")]
    ControlCharacter {
        #[doc = r" The invalid field."]
        field: &'static str,
    },
    #[doc = r" A text identifier exceeds its byte limit."]
    #[error("{field} is {actual} bytes; maximum is {maximum}")]
    TextTooLarge {
        #[doc = r" The invalid field."]
        field: &'static str,
        #[doc = r" The submitted UTF-8 byte count."]
        actual: usize,
        #[doc = r" The maximum allowed UTF-8 byte count."]
        maximum: usize,
    },
    #[doc = r" A configured resource limit is zero."]
    #[error("{limit} must be greater than zero")]
    ZeroLimit {
        #[doc = r" The invalid limit."]
        limit: &'static str,
    },
    #[doc = r" No source-to-wallet mappings were supplied."]
    #[error("at least one source-to-wallet mapping is required")]
    EmptySources,
    #[doc = r" More source mappings were submitted than allowed."]
    #[error("source mapping count {actual} exceeds maximum {maximum}")]
    TooManySources {
        #[doc = r" The submitted mapping count."]
        actual: usize,
        #[doc = r" The maximum allowed mapping count."]
        maximum: usize,
    },
    #[doc = r" One source was mapped to different logical wallets."]
    #[error("source {source_id} maps to both {first} and {second}")]
    ConflictingSourceWallets {
        #[doc = r" The conflicting source."]
        source_id: SourceId,
        #[doc = r" The first logical wallet in canonical order."]
        first: ConnectionId,
        #[doc = r" The second logical wallet in canonical order."]
        second: ConnectionId,
    },
    #[doc = r" More claims were submitted than allowed."]
    #[error("ownership claim count {actual} exceeds maximum {maximum}")]
    TooManyClaims {
        #[doc = r" The submitted claim count."]
        actual: usize,
        #[doc = r" The maximum allowed claim count."]
        maximum: usize,
    },
    #[doc = r" A claim references a source without a logical-wallet mapping."]
    #[error("ownership claim references unknown source {source_id}")]
    UnknownSource {
        #[doc = r" The unmapped source."]
        source_id: SourceId,
    },
    #[doc = r" A claimed script exceeds the configured serialized byte limit."]
    #[error("claimed script is {actual} bytes; maximum is {maximum}")]
    ScriptTooLarge {
        #[doc = r" The submitted serialized script length."]
        actual: usize,
        #[doc = r" The maximum allowed serialized script length."]
        maximum: usize,
    },
}
