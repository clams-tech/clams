#![doc = "Offline absorption and optional hydration of LND wallet transaction rows."]

use std::collections::BTreeMap;

use bitcoin::{BlockHash, Network, Transaction, Txid, consensus::deserialize};
use clams_ledger::{ConnectionId, OnchainSourceId};
use clams_source::lnd_rest::LndImportTransaction;
use clams_source::transactions::{
    NativeTransactionLimits, NativeTransactionObservation, NativeTransactionRecord,
    TransactionDecodeError,
};
use clams_source::{OriginalPayload, RecordEncoding};
use clams_storage_sqlite::{LndCheckpoint, LndRecordBytes, LndRecordEncoding};

use super::super::chain_fill::{LndChainFill, fill, lookup};
use super::super::sync::native::absorb_transaction_record;
use super::{CHECKPOINT_CHUNK, LndJsonImportError};
use crate::Engine;
use crate::connections::chain_sync::Found;
use crate::connections::onchain_source::{
    OnchainClient, open_onchain_source_client, resolve_onchain_source,
};

const MAX_FILL_BYTES: usize = clams_journal::statement::MAX_STATEMENT_ORIGINAL_BYTES;

pub(super) struct TransactionImportOutcome {
    pub(super) records: usize,
    pub(super) changed: bool,
    pub(super) skipped: usize,
    pub(super) review_rows: usize,
    pub(super) chain_fill: Option<LndChainFill>,
}

pub(super) fn preview(
    rows: &[LndImportTransaction<'_>],
) -> Result<(usize, usize, usize), LndJsonImportError> {
    let limits = tx_limits();
    let mut records: usize = 0;
    let mut skipped: usize = 0;
    let mut review_rows: usize = 0;
    for row in rows {
        if !row.has_raw_tx {
            review_rows = review_rows.saturating_add(1);
            continue;
        }
        let decoded = decode_row(row.original, limits)?;
        let height = decoded
            .observed()
            .block_height
            .map_or(0, |value| u32::try_from(value).unwrap_or_default());
        if height == 0 {
            skipped = skipped.saturating_add(1);
        } else {
            records = records.saturating_add(1);
        }
    }
    Ok((records, skipped, review_rows))
}

pub(super) fn import(
    engine: &mut Engine,
    connection_id: ConnectionId,
    network: Network,
    rows: &[LndImportTransaction<'_>],
    hydrate: Option<OnchainSourceId>,
) -> Result<TransactionImportOutcome, LndJsonImportError> {
    let limits = tx_limits();
    let client = hydrate
        .map(|source_id| open_client(engine, source_id))
        .transpose()?;
    let fetched = fetch_missing_raw(client.as_ref(), rows)?;
    let mut records: usize = 0;
    let mut skipped: usize = 0;
    let mut review_rows: usize = 0;
    let mut changed = false;
    for chunk in rows.chunks(CHECKPOINT_CHUNK) {
        let mut checkpoint = LndCheckpoint::new(connection_id, network);
        for row in chunk {
            let record = if row.has_raw_tx {
                decode_row(row.original, limits)?
            } else if let Some(found) = fetched.get(&row.txid) {
                synthesize_hydrated_record(row.original, found)?
            } else {
                review_rows = review_rows.saturating_add(1);
                continue;
            };
            let raw = LndRecordBytes {
                encoding: LndRecordEncoding::Json,
                bytes: row.original.to_vec(),
            };
            if absorb_transaction_record(&record, raw, &mut checkpoint).is_some() {
                records = records.saturating_add(1);
            } else {
                skipped = skipped.saturating_add(1);
            }
        }
        if !checkpoint.chain.transactions.is_empty() {
            let written = engine.store.write_lnd_checkpoint(&checkpoint)?;
            changed |= written.records > 0 || written.cursors > 0;
        }
    }
    let chain_fill = hydrate_channels(engine, connection_id, network, client.as_ref())?;
    if chain_fill.is_some_and(|fill| fill.committed > 0) {
        changed = true;
    }
    Ok(TransactionImportOutcome {
        records,
        changed,
        skipped,
        review_rows,
        chain_fill,
    })
}

pub(super) fn hydrate_with_source(
    engine: &mut Engine,
    connection_id: ConnectionId,
    network: Network,
    source_id: OnchainSourceId,
) -> Result<LndChainFill, LndJsonImportError> {
    let client = open_client(engine, source_id)?;
    fill(engine, connection_id, network, &client, MAX_FILL_BYTES)
        .map_err(|error| LndJsonImportError::Hydrate(error.to_string()))
}

fn hydrate_channels(
    engine: &mut Engine,
    connection_id: ConnectionId,
    network: Network,
    client: Option<&OnchainClient>,
) -> Result<Option<LndChainFill>, LndJsonImportError> {
    let Some(client) = client else {
        return Ok(None);
    };
    fill(engine, connection_id, network, client, MAX_FILL_BYTES)
        .map(Some)
        .map_err(|error| LndJsonImportError::Hydrate(error.to_string()))
}

fn fetch_missing_raw(
    client: Option<&OnchainClient>,
    rows: &[LndImportTransaction<'_>],
) -> Result<BTreeMap<Txid, Found>, LndJsonImportError> {
    let Some(client) = client else {
        return Ok(BTreeMap::new());
    };
    let missing: Vec<Txid> = rows
        .iter()
        .filter(|row| !row.has_raw_tx)
        .map(|row| row.txid)
        .collect();
    if missing.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut by_txid = BTreeMap::new();
    for chunk in missing.chunks(CHECKPOINT_CHUNK) {
        let found = lookup(client, MAX_FILL_BYTES, chunk)
            .map_err(|error| LndJsonImportError::Hydrate(error.to_string()))?;
        for item in found {
            by_txid.insert(item.txid, item);
        }
    }
    Ok(by_txid)
}

fn open_client(
    engine: &Engine,
    source_id: OnchainSourceId,
) -> Result<OnchainClient, LndJsonImportError> {
    let read = engine.read()?;
    let source = resolve_onchain_source(&read, source_id)?;
    let proxy = read.settings()?.tor_proxy;
    open_onchain_source_client(&source, MAX_FILL_BYTES)
        .and_then(|client| client.with_proxy(proxy.as_ref()))
        .map_err(|error| LndJsonImportError::Hydrate(error.to_string()))
}

fn tx_limits() -> NativeTransactionLimits {
    let max = super::super::MAX_RESPONSE_BYTES;
    NativeTransactionLimits {
        max_payload_bytes: max,
        max_transaction_bytes: max,
    }
}

fn decode_row(
    original: &[u8],
    limits: NativeTransactionLimits,
) -> Result<NativeTransactionRecord, TransactionDecodeError> {
    let payload = OriginalPayload::new(original.to_vec(), RecordEncoding::Json);
    crate::projection::decode_lnd_native_transaction(&payload, limits)
}

fn synthesize_hydrated_record(
    original: &[u8],
    found: &Found,
) -> Result<NativeTransactionRecord, LndJsonImportError> {
    let tx: Transaction = deserialize(&found.bytes)
        .map_err(|error| LndJsonImportError::Hydrate(error.to_string()))?;
    let object: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(original)
        .map_err(|error| LndJsonImportError::Hydrate(error.to_string()))?;
    let height = found
        .block
        .as_ref()
        .map(|block| i64::from(block.height))
        .or_else(|| json_i64(&object, "block_height"));
    let block_hash = found
        .block
        .as_ref()
        .map(|block| <BlockHash as bitcoin::hashes::Hash>::from_byte_array(block.hash))
        .or_else(|| {
            object
                .get("block_hash")
                .and_then(serde_json::Value::as_str)
                .filter(|text| !text.is_empty())
                .and_then(|text| text.parse().into_iter().next())
        });
    let timestamp_seconds = found
        .block
        .as_ref()
        .map(|block| i64::from(block.time))
        .or_else(|| json_i64(&object, "time_stamp"));
    let outputs = extract_output_flags(&object, tx.output.len());
    let inputs = extract_input_flags(&object, tx.input.len());
    Ok(NativeTransactionRecord::from_archive(
        (tx, found.bytes.clone()),
        NativeTransactionObservation {
            block_height: height,
            block_hash,
            confirmations: None,
            timestamp_seconds,
            transaction_index: None,
        },
        (&outputs, &inputs),
    ))
}

fn json_i64(object: &serde_json::Map<String, serde_json::Value>, field: &str) -> Option<i64> {
    match object.get(field)? {
        serde_json::Value::Number(number) => number.as_i64(),
        serde_json::Value::String(text) => text.parse().into_iter().next(),
        serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Array(_)
        | serde_json::Value::Object(_) => None,
    }
}

fn extract_output_flags(
    object: &serde_json::Map<String, serde_json::Value>,
    count: usize,
) -> Vec<Option<bool>> {
    let mut flags = vec![None; count];
    let Some(rows) = object
        .get("output_details")
        .and_then(serde_json::Value::as_array)
    else {
        return flags;
    };
    for row in rows {
        let Some(map) = row.as_object() else {
            continue;
        };
        let index = json_i64(map, "output_index")
            .and_then(|value| usize::try_from(value).into_iter().next());
        let owned = map
            .get("is_our_address")
            .and_then(serde_json::Value::as_bool);
        if let (Some(index), Some(owned)) = (index, owned)
            && let Some(slot) = flags.get_mut(index)
        {
            *slot = Some(owned);
        }
    }
    flags
}

fn extract_input_flags(
    object: &serde_json::Map<String, serde_json::Value>,
    count: usize,
) -> Vec<Option<bool>> {
    let Some(rows) = object
        .get("previous_outpoints")
        .and_then(serde_json::Value::as_array)
    else {
        return vec![None; count];
    };
    if rows.len() != count {
        return vec![None; count];
    }
    rows.iter()
        .map(|row| {
            row.as_object()?
                .get("is_our_output")
                .and_then(serde_json::Value::as_bool)
        })
        .collect()
}
