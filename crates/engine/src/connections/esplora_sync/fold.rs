#![doc = "Folds Esplora confirmed history into the rows the archive keeps."]

use std::collections::BTreeMap;

use bitcoin::{Txid, hashes::Hash as _};
use clams_source::esplora::{HistoryEntry, ScriptHash};
use clams_storage_sqlite::{
    ChainHeader, ChainPrevout, ConnectionTransaction, MAX_CHECKPOINT_ITEMS, WatchedScript,
};

use super::error::EsploraSyncError;

#[doc = "A confirmed history row reduced to what the archive keeps."]
pub(super) struct Observed {
    pub(super) txid: Txid,
    pub(super) header: ChainHeader,
    pub(super) prevouts: Vec<ChainPrevout>,
}

#[doc = "One script's confirmed history, newest first."]
pub(super) struct History {
    pub(super) entries: Vec<Observed>,
    pub(super) anchored: bool,
}

#[doc = "The provider's change key of a script: its confirmed transaction count and newest confirmed txid."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Status {
    pub(super) count: u64,
    pub(super) newest: Txid,
}

const COUNT_BYTES: usize = 8;

impl Status {
    pub(super) fn encode(self) -> Vec<u8> {
        let mut bytes = self.count.to_be_bytes().to_vec();
        bytes.extend(self.newest.to_byte_array());
        bytes
    }

    pub(super) fn decode(bytes: &[u8]) -> Option<Self> {
        let (count, rest) = bytes.split_first_chunk::<COUNT_BYTES>()?;
        let (newest, tail) = rest.split_first_chunk::<32>()?;
        tail.is_empty().then(|| Self {
            count: u64::from_be_bytes(*count),
            newest: Txid::from_byte_array(*newest),
        })
    }
}

pub(super) fn script_hash_bytes(script: &[u8]) -> [u8; 32] {
    *ScriptHash::from_script(bitcoin::Script::from_bytes(script)).as_bytes()
}

#[doc = "Reduces a history row to its archive facts; `None` for a row that is not confirmed."]
pub(super) fn observe(
    entry: &HistoryEntry,
    script: &[u8],
) -> Result<Option<Observed>, EsploraSyncError> {
    let status = &entry.status;
    if !status.confirmed {
        return Ok(None);
    }
    let (Some(height), Some(hash), Some(time)) =
        (status.block_height, status.block_hash, status.block_time)
    else {
        return Err(EsploraSyncError::MissingCoordinates);
    };
    let prevouts = entry
        .spent_outputs
        .iter()
        .flatten()
        .filter(|spent| spent.output.script_pubkey.as_bytes() == script)
        .map(|spent| ChainPrevout {
            txid: spent.outpoint.txid,
            vout: spent.outpoint.vout,
            value: spent.output.value.to_sat(),
            script: script.to_vec(),
        })
        .collect();
    Ok(Some(Observed {
        txid: entry.txid,
        header: ChainHeader {
            height,
            hash: hash.to_byte_array(),
            time: u32::try_from(time)?,
            header: None,
        },
        prevouts,
    }))
}

#[doc = "The watched-script row for a script whose history was just read."]
pub(super) fn watched(
    member: u32,
    index: u32,
    script: &[u8],
    status: Option<Status>,
) -> WatchedScript {
    WatchedScript {
        member,
        index,
        script_hash: script_hash_bytes(script),
        script: script.to_vec(),
        status: status.map(Status::encode),
    }
}

#[doc = "The status a complete history implies."]
pub(super) fn status_of(history: &History) -> Result<Option<Status>, EsploraSyncError> {
    let Some(first) = history.entries.first() else {
        return Ok(None);
    };
    Ok(Some(Status {
        count: u64::try_from(history.entries.len())?,
        newest: first.txid,
    }))
}

#[doc = "Everything a round learned: confirmed pairs, block coordinates and owned prevouts, each once."]
#[derive(Default)]
pub(super) struct Harvest {
    pub(super) confirmed: BTreeMap<Txid, u32>,
    headers: BTreeMap<u32, ChainHeader>,
    prevouts: BTreeMap<(Txid, u32), ChainPrevout>,
}

impl Harvest {
    #[doc = "Folds a script's rows in; true when the script has any confirmed history."]
    pub(super) fn absorb(&mut self, entries: Vec<Observed>) -> bool {
        let used = !entries.is_empty();
        for observed in entries {
            self.confirmed.insert(observed.txid, observed.header.height);
            self.headers.insert(observed.header.height, observed.header);
            for prevout in observed.prevouts {
                self.prevouts.insert((prevout.txid, prevout.vout), prevout);
            }
        }
        used
    }

    #[doc = "Rejects a harvest no single checkpoint could hold."]
    pub(super) fn check_bounds(&self) -> Result<(), EsploraSyncError> {
        for (resource, actual) in [
            ("script history transactions", self.confirmed.len()),
            ("script history prevouts", self.prevouts.len()),
        ] {
            if actual > MAX_CHECKPOINT_ITEMS {
                return Err(EsploraSyncError::LimitExceeded {
                    resource,
                    limit: MAX_CHECKPOINT_ITEMS,
                    actual,
                });
            }
        }
        Ok(())
    }

    #[doc = "Moves the block coordinates at or above `from` out of the harvest, highest last."]
    pub(super) fn take_headers_from(&mut self, from: u32) -> BTreeMap<u32, ChainHeader> {
        self.headers.split_off(&from)
    }

    pub(super) fn headers(&self) -> Vec<ChainHeader> {
        self.headers.values().cloned().collect()
    }

    pub(super) fn prevouts(&self) -> Vec<ChainPrevout> {
        self.prevouts.values().cloned().collect()
    }

    pub(super) fn connection_transactions(&self) -> Vec<ConnectionTransaction> {
        self.confirmed
            .iter()
            .map(|(txid, height)| ConnectionTransaction {
                txid: *txid,
                height: *height,
            })
            .collect()
    }
}
