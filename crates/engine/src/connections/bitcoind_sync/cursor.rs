#![doc = "Cursor encoding of the last block a complete Bitcoin Core scan processed."]

use bitcoin::{BlockHash, hashes::Hash as _};
use clams_storage_sqlite::ChainTip;

use super::error::BitcoindSyncError;

#[doc = "Stream holding the last block a complete scan processed."]
pub(super) const SCANNED_STREAM: &str = "scanned";

pub(super) fn encode(tip: ChainTip) -> Vec<u8> {
    let mut bytes = tip.height.to_be_bytes().to_vec();
    bytes.extend(tip.hash);
    bytes
}

pub(super) fn decode(bytes: &[u8]) -> Result<ChainTip, BitcoindSyncError> {
    let (height, hash) = bytes
        .split_first_chunk::<4>()
        .ok_or(BitcoindSyncError::Cursor)?;
    Ok(ChainTip {
        height: u32::from_be_bytes(*height),
        hash: <[u8; 32]>::try_from(hash).or(Err(BitcoindSyncError::Cursor))?,
    })
}

pub(super) fn tip_of(height: u32, hash: BlockHash) -> ChainTip {
    ChainTip {
        height,
        hash: hash.to_byte_array(),
    }
}
