#![doc = "Mapped Liquid consensus, confirmation and explicitly observed output facts."]

use crate::statement::chain_row::{self, Block, OriginalRow, block, field};
use bitcoin::hex::FromHex as _;
use clams_source::csv_mapping::{CsvRow, CsvRows};
use clams_storage_sqlite::{LiquidHeader, MAX_SCRIPT_BYTES};
use elements::{AssetId, OutPoint, Script, Transaction, Txid, hashes::Hash as _};
use serde::{Deserialize, Serialize};

pub(super) const MAX_TRANSACTION_BYTES: usize = 4_000_000;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub(super) number: u64,
    byte_start: u64,
    byte_end: u64,
    pub(super) txid: Option<Txid>,
    pub(super) facts: Result<Facts, String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct Facts {
    pub(super) consensus: Option<Vec<u8>>,
    block: Option<Block>,
    pub(super) outputs: Vec<Observed>,
    pub(super) prevouts: Vec<Observed>,
    pub(super) parents: Vec<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Observed {
    pub(super) txid: Option<Txid>,
    pub(super) vout: u32,
    pub(super) asset_id: AssetId,
    pub(super) value: u64,
    pub(super) script_pubkey: Script,
}

impl Row {
    pub(super) fn original(&self, review: Option<String>) -> OriginalRow {
        OriginalRow {
            row_number: self.number,
            byte_start: self.byte_start,
            byte_end: self.byte_end,
            txid: self.txid.map(super::evidence::archive_id),
            review,
        }
    }

    pub(super) fn evidence_binding(&self) -> Result<String, serde_json::Error> {
        chain_row::evidence_binding(&(&self.txid, &self.facts))
    }
}

impl Facts {
    pub(super) fn confirmation(&self) -> Option<LiquidHeader> {
        let block = self.block.as_ref()?;
        Some(LiquidHeader {
            hash: block.hash.to_byte_array(),
            height: block.height,
            time: block.time,
            header: None,
        })
    }
}

pub(super) fn rows(csv: &CsvRows<'_>) -> Vec<Row> {
    chain_row::decode(csv, "Liquid", parse, |row, txid, facts| Row {
        number: row.row_number,
        byte_start: row.byte_start,
        byte_end: row.byte_end,
        txid,
        facts,
    })
}

fn parse(row: &CsvRow<'_>, txid: Txid) -> Result<(Txid, Facts), String> {
    let consensus = field(row, "raw_transaction").map(bytes).transpose()?;
    let identity = match &consensus {
        Some(bytes) => transaction(bytes)?.txid(),
        None => txid,
    };
    let parent_text: Vec<String> = json(row, "parent_transactions")?;
    let parents = parent_text
        .iter()
        .map(|text| {
            let consensus = bytes(text)?;
            transaction(&consensus)?;
            Ok(consensus)
        })
        .collect::<Result<Vec<_>, String>>()?;
    let block = block(row)?;
    if block.as_ref().is_some_and(|block| block.height == 0) {
        return Err("Liquid statement confirmation height must be positive".into());
    }
    Ok((
        identity,
        Facts {
            consensus,
            block,
            outputs: json(row, "outputs")?,
            prevouts: json(row, "prevouts")?,
            parents,
        },
    ))
}

fn json<T: serde::de::DeserializeOwned + Default>(
    row: &CsvRow<'_>,
    name: &str,
) -> Result<T, String> {
    field(row, name)
        .map(serde_json::from_str)
        .transpose()
        .map(Option::unwrap_or_default)
        .map_err(|error| format!("invalid Liquid {name} JSON: {error}"))
}

fn bytes(value: &str) -> Result<Vec<u8>, String> {
    let consensus = Vec::from_hex(value)
        .map_err(|error| format!("Liquid consensus transaction is not hexadecimal: {error}"))?;
    if consensus.len() > MAX_TRANSACTION_BYTES {
        return Err("Liquid transaction exceeds the size limit".into());
    }
    Ok(consensus)
}

pub(super) fn transaction(bytes: &[u8]) -> Result<Transaction, String> {
    elements::encode::deserialize(bytes)
        .map_err(|error| format!("invalid Liquid consensus transaction: {error}"))
}

impl Observed {
    pub(super) fn point(&self, fallback: Option<Txid>) -> Result<OutPoint, String> {
        if self.script_pubkey.len() > MAX_SCRIPT_BYTES {
            return Err("Liquid observed output script exceeds its size limit".into());
        }
        let txid = self
            .txid
            .or(fallback)
            .ok_or("Liquid previous output must name its parent txid")?;
        Ok(OutPoint::new(txid, self.vout))
    }
}
