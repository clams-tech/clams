#![doc = "One exact script of a Liquid connection's finite scope with its descriptor position."]

use std::collections::BTreeMap;

use bitcoin::{Txid, hashes::Hash as _};
use clams_source::electrum::{HistoryEntry, ScriptHash};
use clams_storage_sqlite::WatchedScript;

use super::error::LiquidSyncError;

#[doc = "One exact script of a Liquid connection's finite scope, with its descriptor position."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiquidScript {
    #[doc = "Descriptor member ordinal."]
    pub member: u32,
    #[doc = "Derivation index inside the member."]
    pub index: u32,
    #[doc = "Raw scriptPubKey bytes."]
    pub script: Vec<u8>,
}

impl LiquidScript {
    #[doc = "Builds one scoped Liquid script at `member` and `index`."]
    #[must_use]
    pub const fn new(member: u32, index: u32, script: Vec<u8>) -> Self {
        Self {
            member,
            index,
            script,
        }
    }

    pub(super) fn script_hash(&self) -> ScriptHash {
        ScriptHash::from_script(bitcoin::Script::from_bytes(&self.script))
    }

    pub(super) fn watched(&self, status: Option<Vec<u8>>) -> WatchedScript {
        WatchedScript {
            member: self.member,
            index: self.index,
            script_hash: *self.script_hash().as_bytes(),
            script: self.script.clone(),
            status,
        }
    }
}

#[doc = "Confirmed `(txid, height)` pairs; rows below height 1 never reach the archive."]
pub(super) type Confirmed = BTreeMap<Txid, u32>;

pub(super) fn merge_confirmed(
    confirmed: &mut Confirmed,
    entries: &[HistoryEntry],
) -> Result<(), LiquidSyncError> {
    for entry in entries.iter().filter(|entry| entry.height >= 1) {
        confirmed.insert(entry.txid, u32::try_from(entry.height)?);
    }
    Ok(())
}

#[doc = "Transaction ids of every ordinary input of `bytes`; null and peg-in prevouts name no Liquid parent."]
pub(super) fn parent_txids(bytes: &[u8]) -> Result<Vec<Txid>, LiquidSyncError> {
    let transaction: elements::Transaction = elements::encode::deserialize(bytes)?;
    Ok(transaction
        .input
        .iter()
        .filter(|input| !input.is_coinbase() && !input.is_pegin)
        .map(|input| Txid::from_byte_array(input.previous_output.txid.to_byte_array()))
        .collect())
}
