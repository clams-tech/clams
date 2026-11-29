#![doc = "Offline decoding of exported Core Lightning JSON arrays or RPC response objects."]

use std::collections::BTreeSet;
use std::fmt;

use bitcoin::{OutPoint, Txid};
use serde_json::{Value, value::RawValue};

use super::peer_channels::canonical_outpoint;
use super::snapshot::{outpoint as snapshot_outpoint, transaction_id};
use super::{DecodeError, MAX_RESPONSE_BYTES};
use crate::Cause;
use crate::native_json;
use crate::raw_records::array_or_records_object;

#[doc = "Maximum records accepted from one offline Core Lightning JSON export file."]
pub const MAX_IMPORT_RECORDS: usize = 1_000_000;

#[doc = "Native Core Lightning dataset accepted by offline JSON import."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClnImportDataset {
    #[doc = "Invoices (`lightning-cli listinvoices`)."]
    Invoices,
    #[doc = "Outgoing payment parts (`lightning-cli listsendpays`)."]
    Payments,
    #[doc = "Forwards (`lightning-cli listforwards`)."]
    Forwards,
    #[doc = "Channel coin movements (`lightning-cli listchannelmoves`)."]
    ChannelMoves,
    #[doc = "Chain coin movements (`lightning-cli listchainmoves`)."]
    ChainMoves,
    #[doc = "Current peer channels (`lightning-cli listpeerchannels`)."]
    OpenChannels,
    #[doc = "Closed channels (`lightning-cli listclosedchannels`)."]
    ClosedChannels,
    #[doc = "Wallet outputs (`lightning-cli listfunds`)."]
    WalletOutputs,
    #[doc = "Wallet transactions (`lightning-cli listtransactions`)."]
    Transactions,
}

impl ClnImportDataset {
    #[doc = "Canonical CLI kebab-case name of this dataset."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Invoices => "invoices",
            Self::Payments => "payments",
            Self::Forwards => "forwards",
            Self::ChannelMoves => "channel-moves",
            Self::ChainMoves => "chain-moves",
            Self::OpenChannels => "open-channels",
            Self::ClosedChannels => "closed-channels",
            Self::WalletOutputs => "wallet-outputs",
            Self::Transactions => "transactions",
        }
    }

    const fn wrapper_field(self) -> &'static str {
        match self {
            Self::Invoices => "invoices",
            Self::Payments => "payments",
            Self::Forwards => "forwards",
            Self::ChannelMoves => "channelmoves",
            Self::ChainMoves => "chainmoves",
            Self::OpenChannels => "channels",
            Self::ClosedChannels => "closedchannels",
            Self::WalletOutputs => "outputs",
            Self::Transactions => "transactions",
        }
    }
}

#[doc = "One exact Core Lightning JSON row keyed by its positive `created_index`."]
#[derive(Clone, PartialEq, Eq)]
pub struct ClnImportIndexed<'a> {
    #[doc = "Exact raw JSON object bytes borrowed from the imported file."]
    pub original: &'a [u8],
    #[doc = "Positive native `created_index`."]
    pub created_index: u64,
    #[doc = "Native `updated_index`, or `created_index` when omitted."]
    pub updated_index: u64,
}

#[doc = "One exact Core Lightning JSON row keyed by a Bitcoin outpoint."]
#[derive(Clone, PartialEq, Eq)]
pub struct ClnImportOutpoint<'a> {
    #[doc = "Exact raw JSON object bytes borrowed from the imported file."]
    pub original: &'a [u8],
    #[doc = "Funding or wallet outpoint identifying the row."]
    pub outpoint: OutPoint,
}

#[doc = "One exact Core Lightning transaction JSON row."]
#[derive(Clone, PartialEq, Eq)]
pub struct ClnImportTransaction<'a> {
    #[doc = "Exact raw JSON object bytes borrowed from the imported file."]
    pub original: &'a [u8],
    #[doc = "Transaction id reported by the row."]
    pub txid: Txid,
}

#[doc = "Validated offline Core Lightning records ready for archive conversion."]
#[derive(Clone, PartialEq, Eq)]
pub enum ClnImportRecords<'a> {
    #[doc = "Invoices keyed by `created_index`."]
    Invoices(Vec<ClnImportIndexed<'a>>),
    #[doc = "Send-payment parts keyed by `created_index`."]
    Payments(Vec<ClnImportIndexed<'a>>),
    #[doc = "Settled forwards keyed by `created_index`, plus the count of non-settled rows skipped."]
    Forwards {
        #[doc = "Settled forward rows."]
        rows: Vec<ClnImportIndexed<'a>>,
        #[doc = "Count of offered, failed, or `local_failed` forward rows skipped."]
        skipped: usize,
    },
    #[doc = "Channel movements keyed by `created_index`."]
    ChannelMoves(Vec<ClnImportIndexed<'a>>),
    #[doc = "Chain movements keyed by `created_index`."]
    ChainMoves(Vec<ClnImportIndexed<'a>>),
    #[doc = "Peer channels keyed by funding outpoint."]
    OpenChannels(Vec<ClnImportOutpoint<'a>>),
    #[doc = "Closed channels keyed by funding outpoint."]
    ClosedChannels(Vec<ClnImportOutpoint<'a>>),
    #[doc = "Wallet outputs keyed by output outpoint."]
    WalletOutputs(Vec<ClnImportOutpoint<'a>>),
    #[doc = "Wallet transactions keyed by txid."]
    Transactions(Vec<ClnImportTransaction<'a>>),
}

#[doc = "Decodes one offline Core Lightning JSON export (top-level array or native wrapper object) within `max_bytes`."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Rejects oversized payloads, malformed or duplicate-key JSON, missing or duplicate native identities, and unknown forward statuses."]
pub fn decode_import_dataset(
    dataset: ClnImportDataset,
    bytes: &[u8],
    max_bytes: usize,
) -> Result<ClnImportRecords<'_>, DecodeError> {
    if max_bytes == 0 {
        return Err(DecodeError::InvalidLimits);
    }
    if bytes.len() > max_bytes {
        return Err(DecodeError::PayloadTooLarge);
    }
    let entries = array_or_records_object(
        bytes,
        dataset.wrapper_field(),
        MAX_IMPORT_RECORDS,
        "a Core Lightning record array or response object",
    )
    .map_err(DecodeError::InvalidJson)?;
    if entries.too_large {
        return Err(DecodeError::PageTooLarge);
    }
    for entry in &entries.records {
        if entry.get().len() > MAX_RESPONSE_BYTES {
            return Err(DecodeError::PayloadTooLarge);
        }
    }
    match dataset {
        ClnImportDataset::Invoices => {
            decode_indexed(entries.records).map(ClnImportRecords::Invoices)
        }
        ClnImportDataset::Payments => {
            decode_indexed(entries.records).map(ClnImportRecords::Payments)
        }
        ClnImportDataset::Forwards => decode_forwards(entries.records),
        ClnImportDataset::ChannelMoves => {
            decode_created(entries.records).map(ClnImportRecords::ChannelMoves)
        }
        ClnImportDataset::ChainMoves => {
            decode_created(entries.records).map(ClnImportRecords::ChainMoves)
        }
        ClnImportDataset::OpenChannels => decode_outpoints(entries.records, canonical_outpoint)
            .map(ClnImportRecords::OpenChannels),
        ClnImportDataset::ClosedChannels => decode_outpoints(entries.records, |object| {
            snapshot_outpoint(object, "funding_txid", "funding_outnum")
        })
        .map(ClnImportRecords::ClosedChannels),
        ClnImportDataset::WalletOutputs => decode_outpoints(entries.records, |object| {
            snapshot_outpoint(object, "txid", "output")
        })
        .map(ClnImportRecords::WalletOutputs),
        ClnImportDataset::Transactions => {
            decode_transactions(entries.records).map(ClnImportRecords::Transactions)
        }
    }
}

fn decode_created(records: Vec<&RawValue>) -> Result<Vec<ClnImportIndexed<'_>>, DecodeError> {
    let mut seen = BTreeSet::new();
    let mut rows = Vec::with_capacity(records.len());
    for raw in records {
        let original = raw.get().as_bytes();
        let object = native_json::object(original).map_err(DecodeError::InvalidJson)?;
        let created_index = positive_created_index(&object)?;
        if !seen.insert(created_index) {
            return Err(DecodeError::InvalidIdentity(Cause::Rejected));
        }
        rows.push(ClnImportIndexed {
            original,
            created_index,
            updated_index: created_index,
        });
    }
    Ok(rows)
}

fn decode_indexed(records: Vec<&RawValue>) -> Result<Vec<ClnImportIndexed<'_>>, DecodeError> {
    let mut seen = BTreeSet::new();
    let mut rows = Vec::with_capacity(records.len());
    for raw in records {
        let original = raw.get().as_bytes();
        let object = native_json::object(original).map_err(DecodeError::InvalidJson)?;
        let created_index = positive_created_index(&object)?;
        if !seen.insert(created_index) {
            return Err(DecodeError::InvalidIdentity(Cause::Rejected));
        }
        let updated_index = optional_updated_index(&object, created_index)?;
        rows.push(ClnImportIndexed {
            original,
            created_index,
            updated_index,
        });
    }
    Ok(rows)
}

fn decode_forwards(records: Vec<&RawValue>) -> Result<ClnImportRecords<'_>, DecodeError> {
    let mut seen = BTreeSet::new();
    let mut rows = Vec::new();
    let mut skipped: usize = 0;
    for raw in records {
        let original = raw.get().as_bytes();
        let object = native_json::object(original).map_err(DecodeError::InvalidJson)?;
        let status = object
            .get("status")
            .and_then(Value::as_str)
            .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
        match status {
            "settled" => {
                let created_index = positive_created_index(&object)?;
                if !seen.insert(created_index) {
                    return Err(DecodeError::InvalidIdentity(Cause::Rejected));
                }
                let updated_index = optional_updated_index(&object, created_index)?;
                rows.push(ClnImportIndexed {
                    original,
                    created_index,
                    updated_index,
                });
            }
            "offered" | "failed" | "local_failed" => {
                skipped = skipped.saturating_add(1);
            }
            _ => return Err(DecodeError::InvalidField(Cause::Rejected)),
        }
    }
    Ok(ClnImportRecords::Forwards { rows, skipped })
}

fn decode_outpoints(
    records: Vec<&RawValue>,
    parse: impl Fn(&serde_json::Map<String, Value>) -> Result<OutPoint, DecodeError>,
) -> Result<Vec<ClnImportOutpoint<'_>>, DecodeError> {
    let mut seen = BTreeSet::new();
    let mut rows = Vec::with_capacity(records.len());
    for raw in records {
        let original = raw.get().as_bytes();
        let object = native_json::object(original).map_err(DecodeError::InvalidJson)?;
        let outpoint = parse(&object)?;
        if !seen.insert(outpoint) {
            return Err(DecodeError::InvalidIdentity(Cause::Rejected));
        }
        rows.push(ClnImportOutpoint { original, outpoint });
    }
    Ok(rows)
}

fn decode_transactions(
    records: Vec<&RawValue>,
) -> Result<Vec<ClnImportTransaction<'_>>, DecodeError> {
    let mut seen = BTreeSet::new();
    let mut rows = Vec::with_capacity(records.len());
    for raw in records {
        let original = raw.get().as_bytes();
        let object = native_json::object(original).map_err(DecodeError::InvalidJson)?;
        let txid = transaction_id(&object)?;
        if !seen.insert(txid) {
            return Err(DecodeError::InvalidIdentity(Cause::Rejected));
        }
        rows.push(ClnImportTransaction { original, txid });
    }
    Ok(rows)
}

fn positive_created_index(object: &serde_json::Map<String, Value>) -> Result<u64, DecodeError> {
    object
        .get("created_index")
        .and_then(Value::as_u64)
        .filter(|index| *index > 0)
        .ok_or(DecodeError::InvalidIdentity(Cause::Rejected))
}

fn optional_updated_index(
    object: &serde_json::Map<String, Value>,
    fallback: u64,
) -> Result<u64, DecodeError> {
    match object.get("updated_index") {
        None | Some(Value::Null) => Ok(fallback),
        Some(value) => value
            .as_u64()
            .ok_or(DecodeError::InvalidField(Cause::Rejected)),
    }
}

impl fmt::Debug for ClnImportIndexed<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ClnImportIndexed")
            .field("created_index", &self.created_index)
            .field("updated_index", &self.updated_index)
            .field("bytes", &self.original.len())
            .finish()
    }
}

impl fmt::Debug for ClnImportOutpoint<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ClnImportOutpoint")
            .field("outpoint", &self.outpoint)
            .field("bytes", &self.original.len())
            .finish()
    }
}

impl fmt::Debug for ClnImportTransaction<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ClnImportTransaction")
            .field("txid", &self.txid)
            .field("bytes", &self.original.len())
            .finish()
    }
}

impl fmt::Debug for ClnImportRecords<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (variant, count) = match self {
            Self::Invoices(rows) => ("Invoices", rows.len()),
            Self::Payments(rows) => ("Payments", rows.len()),
            Self::Forwards { rows, .. } => ("Forwards", rows.len()),
            Self::ChannelMoves(rows) => ("ChannelMoves", rows.len()),
            Self::ChainMoves(rows) => ("ChainMoves", rows.len()),
            Self::OpenChannels(rows) => ("OpenChannels", rows.len()),
            Self::ClosedChannels(rows) => ("ClosedChannels", rows.len()),
            Self::WalletOutputs(rows) => ("WalletOutputs", rows.len()),
            Self::Transactions(rows) => ("Transactions", rows.len()),
        };
        formatter
            .debug_struct("ClnImportRecords")
            .field("dataset", &variant)
            .field("count", &count)
            .finish()
    }
}
