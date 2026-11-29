#![doc = "Offline decoding of exported LND JSON arrays or REST response objects."]

use std::collections::BTreeSet;
use std::fmt;

use bitcoin::Txid;
use serde_json::{Value, value::RawValue};

use super::channel_snapshot::{ChannelSnapshotRecord, decode_records as decode_channel_records};
use super::{DecodeError, MAX_RESPONSE_BYTES};
use crate::Cause;
use crate::raw_records::array_or_records_object;
use crate::transactions::{NativeTransactionKind, NativeTransactionLimits, TransactionDecodeError};
use crate::{DatasetKind, OriginalPayload, RecordEncoding, native_json};

#[doc = "Maximum records accepted from one offline LND JSON export file."]
pub const MAX_IMPORT_RECORDS: usize = 1_000_000;

#[doc = "Native LND dataset accepted by offline JSON import."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LndImportDataset {
    #[doc = "Invoices (`lncli listinvoices` or `GET /v1/invoices`)."]
    Invoices,
    #[doc = "Outgoing payments (`lncli listpayments` or `GET /v1/payments`)."]
    Payments,
    #[doc = "Forwarding events (`lncli fwdinghistory` or `POST /v1/switch`)."]
    Forwards,
    #[doc = "Current open channels (`lncli listchannels` or `GET /v1/channels`)."]
    OpenChannels,
    #[doc = "Closed channel summaries (`lncli closedchannels` or `GET /v1/channels/closed`)."]
    ClosedChannels,
    #[doc = "On-chain wallet transactions (`lncli listchaintxns` or `GET /v1/transactions`)."]
    Transactions,
}

impl LndImportDataset {
    #[doc = "Canonical CLI kebab-case name of this dataset."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Invoices => "invoices",
            Self::Payments => "payments",
            Self::Forwards => "forwards",
            Self::OpenChannels => "open-channels",
            Self::ClosedChannels => "closed-channels",
            Self::Transactions => "transactions",
        }
    }

    const fn wrapper_field(self) -> &'static str {
        match self {
            Self::Invoices => "invoices",
            Self::Payments => "payments",
            Self::Forwards => "forwarding_events",
            Self::OpenChannels | Self::ClosedChannels => "channels",
            Self::Transactions => "transactions",
        }
    }
}

#[doc = "One exact LND JSON record keyed by its native positive integer index."]
#[derive(Clone, PartialEq, Eq)]
pub struct LndImportRow<'a> {
    #[doc = "Exact raw JSON object bytes borrowed from the imported file."]
    pub original: &'a [u8],
    #[doc = "Positive native index (`add_index`, `payment_index`, or `timestamp_ns`)."]
    pub key: u64,
}

#[doc = "One exact LND wallet transaction row from an offline JSON export."]
#[derive(Clone, PartialEq, Eq)]
pub struct LndImportTransaction<'a> {
    #[doc = "Exact raw JSON object bytes borrowed from the imported file."]
    pub original: &'a [u8],
    #[doc = "Consensus-proven txid when `has_raw_tx` is true, else the row's validated `tx_hash`."]
    pub txid: Txid,
    #[doc = "Whether the row carried complete consensus `raw_tx_hex` bytes."]
    pub has_raw_tx: bool,
}

#[doc = "Validated offline LND records ready for archive conversion."]
#[derive(Clone, PartialEq, Eq)]
pub enum LndImportRecords<'a> {
    #[doc = "Invoices keyed by `add_index`."]
    Invoices(Vec<LndImportRow<'a>>),
    #[doc = "Payments keyed by `payment_index`."]
    Payments(Vec<LndImportRow<'a>>),
    #[doc = "Forwards keyed by `timestamp_ns`."]
    Forwards(Vec<LndImportRow<'a>>),
    #[doc = "Open channel snapshot keyed by funding outpoint."]
    OpenChannels(Vec<ChannelSnapshotRecord<'a>>),
    #[doc = "Closed channel snapshot keyed by funding outpoint."]
    ClosedChannels(Vec<ChannelSnapshotRecord<'a>>),
    #[doc = "Wallet transactions keyed by txid."]
    Transactions(Vec<LndImportTransaction<'a>>),
}

#[doc = "Decodes one offline LND JSON export (top-level array or native wrapper object) within `max_bytes`."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Rejects oversized payloads, malformed or duplicate-key JSON, missing or duplicate native identities, and invalid transaction or channel fields."]
pub fn decode_import_dataset(
    dataset: LndImportDataset,
    bytes: &[u8],
    max_bytes: usize,
) -> Result<LndImportRecords<'_>, DecodeError> {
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
        "an LND record array or response object",
    )
    .map_err(DecodeError::InvalidJson)?;
    if entries.too_large {
        return Err(DecodeError::PageTooLarge(Cause::Rejected));
    }
    for entry in &entries.records {
        if entry.get().len() > MAX_RESPONSE_BYTES {
            return Err(DecodeError::PayloadTooLarge);
        }
    }
    match dataset {
        LndImportDataset::Invoices => {
            decode_indexed(entries.records, "add_index").map(LndImportRecords::Invoices)
        }
        LndImportDataset::Payments => {
            decode_indexed(entries.records, "payment_index").map(LndImportRecords::Payments)
        }
        LndImportDataset::Forwards => {
            decode_indexed(entries.records, "timestamp_ns").map(LndImportRecords::Forwards)
        }
        LndImportDataset::OpenChannels => {
            decode_channel_records(entries.records, DatasetKind::OpenChannels)
                .map(LndImportRecords::OpenChannels)
        }
        LndImportDataset::ClosedChannels => {
            decode_channel_records(entries.records, DatasetKind::ClosedChannels)
                .map(LndImportRecords::ClosedChannels)
        }
        LndImportDataset::Transactions => {
            decode_transactions(entries.records).map(LndImportRecords::Transactions)
        }
    }
}

fn decode_indexed<'a>(
    records: Vec<&'a RawValue>,
    identity_field: &str,
) -> Result<Vec<LndImportRow<'a>>, DecodeError> {
    let mut seen = BTreeSet::new();
    let mut rows = Vec::with_capacity(records.len());
    for raw in records {
        let original = raw.get().as_bytes();
        let object = native_json::object(original).map_err(DecodeError::InvalidJson)?;
        let key = positive_u64(object.get(identity_field))?;
        if !seen.insert(key) {
            return Err(DecodeError::InvalidOrder(Cause::Rejected));
        }
        rows.push(LndImportRow { original, key });
    }
    Ok(rows)
}

fn decode_transactions(
    records: Vec<&RawValue>,
) -> Result<Vec<LndImportTransaction<'_>>, DecodeError> {
    let mut seen = BTreeSet::new();
    let mut rows = Vec::with_capacity(records.len());
    let limits = NativeTransactionLimits {
        max_payload_bytes: MAX_RESPONSE_BYTES,
        max_transaction_bytes: MAX_RESPONSE_BYTES,
    };
    for raw in records {
        let original = raw.get().as_bytes();
        let object = native_json::object(original).map_err(DecodeError::InvalidJson)?;
        let raw_hex = match object.get("raw_tx_hex") {
            None | Some(Value::Null) => "",
            Some(Value::String(text)) => text.as_str(),
            Some(_) => return Err(DecodeError::InvalidField(Cause::Rejected)),
        };
        let (txid, has_raw_tx) = if raw_hex.is_empty() {
            let hash_text = object
                .get("tx_hash")
                .and_then(Value::as_str)
                .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
            let txid: Txid = hash_text
                .parse()
                .map_err(|error| DecodeError::InvalidField(Cause::from(error)))?;
            (txid, false)
        } else {
            let payload = OriginalPayload::new(original.to_vec(), RecordEncoding::Json);
            let identity = crate::transactions::decode_native_transaction_identity(
                &payload,
                NativeTransactionKind::LndGetTransactions,
                limits,
            )
            .map_err(|error| map_tx_error(&error))?;
            (identity.transaction().compute_txid(), true)
        };
        if !seen.insert(txid) {
            return Err(DecodeError::InvalidOrder(Cause::Rejected));
        }
        rows.push(LndImportTransaction {
            original,
            txid,
            has_raw_tx,
        });
    }
    Ok(rows)
}

fn positive_u64(value: Option<&Value>) -> Result<u64, DecodeError> {
    let parsed = match value {
        Some(Value::Number(number)) => number.as_u64(),
        Some(Value::String(text)) => native_json::parse_canonical_u64(text),
        _ => None,
    }
    .ok_or(DecodeError::InvalidOrder(Cause::Rejected))?;
    if parsed == 0 {
        return Err(DecodeError::InvalidOrder(Cause::Rejected));
    }
    Ok(parsed)
}

const fn map_tx_error(error: &TransactionDecodeError) -> DecodeError {
    match *error {
        TransactionDecodeError::InvalidJson(cause) => DecodeError::InvalidJson(cause),
        TransactionDecodeError::InvalidProtobuf(cause)
        | TransactionDecodeError::InvalidTransaction(cause)
        | TransactionDecodeError::InvalidField(_, cause) => DecodeError::InvalidField(cause),
        TransactionDecodeError::PayloadTooLarge | TransactionDecodeError::TransactionTooLarge => {
            DecodeError::PayloadTooLarge
        }
        TransactionDecodeError::UnsupportedEncoding
        | TransactionDecodeError::MissingField(_)
        | TransactionDecodeError::ConflictingField(_) => DecodeError::InvalidField(Cause::Rejected),
    }
}

impl fmt::Debug for LndImportRow<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("LndImportRow([redacted])")
    }
}

impl fmt::Debug for LndImportTransaction<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("LndImportTransaction([redacted])")
    }
}

impl fmt::Debug for LndImportRecords<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("LndImportRecords([redacted])")
    }
}
