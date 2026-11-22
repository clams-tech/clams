#![doc = "Canonical Bitcoin facts and provenance parsed from each mapped CSV row."]

use crate::statement::chain_row::{self, Block, OriginalRow, block, field};
use bitcoin::{
    BlockHash, OutPoint, Transaction, Txid, consensus::deserialize, hashes::Hash as _,
    hex::FromHex as _,
};
use clams_source::csv_mapping::{CsvRow, CsvRows};
use clams_storage_sqlite::{ChainHeader, ChainPrevout};
use serde::{Deserialize, Serialize};

use crate::connections::chain_sync::Found;

#[derive(Debug)]
pub(super) struct Row {
    pub(super) number: u64,
    byte_start: u64,
    byte_end: u64,
    pub(super) txid: Option<Txid>,
    pub(super) facts: Result<Facts, String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct Facts {
    #[serde(skip_serializing)]
    raw_transaction: Option<Vec<u8>>,
    block: Option<Block>,
    prevouts: Vec<Prevout>,
}

#[derive(Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Prevout {
    txid: Txid,
    vout: u32,
    sats: u64,
    script_pubkey: String,
}

pub(super) fn rows(csv: &CsvRows<'_>) -> Vec<Row> {
    chain_row::decode(csv, "Bitcoin", facts, |row, txid, facts| Row {
        number: row.row_number,
        byte_start: row.byte_start,
        byte_end: row.byte_end,
        txid,
        facts,
    })
}

fn facts(row: &CsvRow<'_>, txid: Txid) -> Result<(Txid, Facts), String> {
    let raw_transaction = field(row, "raw_transaction").map(raw).transpose()?;
    let block = block(row)?;
    let prevouts = field(row, "prevouts")
        .map(serde_json::from_str)
        .transpose()
        .map_err(|error| format!("map prevouts as a JSON array of previous transaction ID, vout, sats and script_pubkey: {error}"))?
        .unwrap_or_default();
    let facts = Facts {
        raw_transaction,
        block,
        prevouts,
    };
    let identity = if let Some(bytes) = &facts.raw_transaction {
        let transaction: Transaction = deserialize(bytes).map_err(|error| {
            format!("raw_transaction is not a Bitcoin consensus transaction: {error}")
        })?;
        facts.spent(&transaction)?;
        transaction.compute_txid()
    } else {
        txid
    };
    Ok((identity, facts))
}

fn raw(value: &str) -> Result<Vec<u8>, String> {
    let bytes = Vec::from_hex(value)
        .map_err(|error| format!("raw_transaction must contain hexadecimal bytes: {error}"))?;
    if bytes.len() > clams_bitcoin::MAX_TRANSACTION_BYTES {
        return Err("raw_transaction exceeds the Bitcoin transaction size limit".into());
    }
    Ok(bytes)
}

impl Facts {
    pub(super) fn found(&self, txid: Txid) -> Option<Found> {
        let block = self.block.as_ref()?;
        Some(Found {
            txid,
            bytes: self.raw_transaction.clone()?,
            block: Some(ChainHeader {
                height: block.height,
                hash: block.hash.to_byte_array(),
                time: block.time,
                header: None,
            }),
            spent: Vec::new(),
        })
    }

    pub(super) fn spent(&self, transaction: &Transaction) -> Result<Vec<ChainPrevout>, String> {
        let mut points = std::collections::BTreeSet::new();
        self.prevouts
            .iter()
            .map(|prevout| {
                let point = OutPoint::new(prevout.txid, prevout.vout);
                if point.is_null()
                    || !transaction
                        .input
                        .iter()
                        .any(|input| input.previous_output == point)
                    || !points.insert(point)
                {
                    return Err("prevouts must identify distinct inputs of this transaction".into());
                }
                let script = Vec::from_hex(&prevout.script_pubkey).map_err(|error| {
                    format!("prevout script_pubkey must contain hexadecimal bytes: {error}")
                })?;
                if script.len() > clams_storage_sqlite::MAX_SCRIPT_BYTES {
                    return Err("prevout script_pubkey exceeds the script size limit".into());
                }
                Ok(ChainPrevout {
                    txid: prevout.txid,
                    vout: prevout.vout,
                    value: prevout.sats,
                    script,
                })
            })
            .collect()
    }
}

impl Row {
    pub(super) fn review(&self) -> Option<&str> {
        match &self.facts {
            Err(reason) => Some(reason),
            Ok(facts) if facts.block.is_none() || facts.raw_transaction.is_none() => {
                Some(super::plan::UNCONFIRMED)
            }
            Ok(_) => None,
        }
    }
}

impl Row {
    pub(super) fn evidence_binding(&self) -> Result<String, serde_json::Error> {
        chain_row::evidence_binding(&(&self.txid, &self.facts))
    }

    pub(super) fn original(&self) -> OriginalRow {
        OriginalRow {
            row_number: self.number,
            byte_start: self.byte_start,
            byte_end: self.byte_end,
            txid: self.txid,
            review: self.review().map(str::to_owned),
        }
    }
}

impl Row {
    pub(super) fn preview(
        &self,
        available: Option<&super::hydrate::Candidate>,
        store: &clams_storage_sqlite::SqliteStorage,
        request: &super::OnchainCsvRequest<'_>,
    ) -> Result<super::OnchainCsvRowPreview, super::OnchainCsvError> {
        let mut preview = super::OnchainCsvRowPreview {
            row_number: self.number,
            txid: self.txid,
            block_hash: None,
            block_height: None,
            block_time: None,
            prevouts: std::collections::BTreeMap::new(),
            outputs: Vec::new(),
            review: None,
        };
        let Ok(facts) = &self.facts else {
            return Ok(preview);
        };
        if let Some(block) = &facts.block {
            preview.block_hash = Some(block.hash);
            preview.block_height = Some(block.height);
            preview.block_time = Some(block.time);
        } else if let Some(block) = available.and_then(|available| available.found.block.as_ref()) {
            preview.block_hash = Some(BlockHash::from_byte_array(block.hash));
            preview.block_height = Some(block.height);
            preview.block_time = Some(block.time);
        }
        if let Some(available) = available {
            preview.prevouts.extend(available.prevouts());
        }
        preview
            .prevouts
            .extend(facts.prevouts.iter().map(|previous| {
                (
                    format!("{}:{}", previous.txid, previous.vout),
                    previous.sats,
                )
            }));
        let bytes = facts
            .raw_transaction
            .as_deref()
            .or_else(|| available.map(|available| available.found.bytes.as_slice()));
        if let Some(bytes) = bytes {
            let transaction: Transaction =
                deserialize(bytes).map_err(super::OnchainCsvError::hydrate)?;
            preview.outputs = transaction
                .output
                .iter()
                .map(|output| output.value.to_sat())
                .collect();
            for input in &transaction.input {
                let point = input.previous_output;
                if available.is_none()
                    && !point.is_null()
                    && let std::collections::btree_map::Entry::Vacant(slot) =
                        preview.prevouts.entry(point.to_string())
                    && let Some(output) = super::hydrate::active_prevout(store, request, point)?
                {
                    slot.insert(output.value.to_sat());
                }
            }
        }
        Ok(preview)
    }
}
