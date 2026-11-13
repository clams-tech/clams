#![doc = "Consensus decoding of Liquid transactions."]
use crate::Cause;
use elements::{BlockHeader, Transaction, encode::deserialize, hex::FromHex};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ConsensusError {
    TooLarge,
    InvalidConsensus(Cause),
}

#[doc = r" Decode a bounded native Elements transaction."]
pub(crate) fn transaction(
    bytes: &[u8],
    max_transaction_bytes: usize,
) -> Result<Transaction, ConsensusError> {
    if bytes.len() > max_transaction_bytes {
        return Err(ConsensusError::TooLarge);
    }
    decode_transaction(bytes)
}

fn decode_transaction(bytes: &[u8]) -> Result<Transaction, ConsensusError> {
    deserialize(bytes).map_err(|error| ConsensusError::InvalidConsensus(Cause::from(error)))
}

#[doc = r" Decode bounded hexadecimal native Elements header bytes."]
pub(crate) fn header_hex(
    bytes: &[u8],
    max_header_bytes: usize,
) -> Result<BlockHeader, ConsensusError> {
    let consensus_bytes = hex_bytes(bytes, max_header_bytes)?;
    deserialize(&consensus_bytes)
        .map_err(|error| ConsensusError::InvalidConsensus(Cause::from(error)))
}

#[doc = r" Decode a bounded hexadecimal native Elements transaction."]
pub(crate) fn transaction_hex(
    bytes: &[u8],
    max_transaction_bytes: usize,
) -> Result<Transaction, ConsensusError> {
    let consensus_bytes = hex_bytes(bytes, max_transaction_bytes)?;
    decode_transaction(&consensus_bytes)
}

fn hex_bytes(bytes: &[u8], max_bytes: usize) -> Result<Vec<u8>, ConsensusError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|error| ConsensusError::InvalidConsensus(Cause::from(error)))?;
    if text.len() % 2 != 0 {
        return Err(ConsensusError::InvalidConsensus(Cause::Rejected));
    }
    if text.len() / 2 > max_bytes {
        return Err(ConsensusError::TooLarge);
    }
    Vec::from_hex(text).map_err(|error| ConsensusError::InvalidConsensus(Cause::from(error)))
}
