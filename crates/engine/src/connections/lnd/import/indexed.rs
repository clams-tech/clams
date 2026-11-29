#![doc = "Inspection and archive writes for indexed LND datasets and channel snapshots."]

use std::collections::BTreeMap;

use bitcoin::Network;
use clams_ledger::{ConnectionId, OnchainSourceId};
use clams_source::lnd_rest::{ChannelSnapshotRecord, LndImportRecords, LndImportRow};
use clams_storage_sqlite::api::catalogue::LndTransport;
use clams_storage_sqlite::{LndChannelSnapshot, LndChannelState, LndCheckpoint};

use super::super::MAX_RESPONSE_BYTES;
use super::super::archive::observations::source_limits;
use super::super::sync::convert::Converter;
use super::super::sync::decode::{ChannelRow, Row};
use super::super::sync::native::known_pushes;
use super::{CHECKPOINT_CHUNK, LndJsonImportError, LndJsonImportReceipt, receipt, transactions};
use crate::Engine;

#[derive(Clone, Copy)]
pub(super) enum Indexed {
    Invoice,
    Payment,
    Forward,
}

fn converter() -> Converter {
    Converter {
        transport: LndTransport::Rest,
        limits: source_limits(),
    }
}

pub(super) fn inspect_decoded(
    decoded: &LndImportRecords<'_>,
) -> Result<(usize, usize, usize), LndJsonImportError> {
    let converter = converter();
    Ok(match decoded {
        LndImportRecords::Invoices(rows) => {
            let reviews = rows
                .iter()
                .filter(|row| converter.invoice(&to_row(row)).payment_hash.is_none())
                .count();
            (rows.len(), 0, reviews)
        }
        LndImportRecords::Payments(rows) => {
            let reviews = rows
                .iter()
                .filter(|row| converter.payment(&to_row(row)).payment_hash.is_none())
                .count();
            (rows.len(), 0, reviews)
        }
        LndImportRecords::Forwards(rows) => {
            let reviews = rows
                .iter()
                .filter(|row| converter.forward(&to_row(row)).in_channel.is_none())
                .count();
            (rows.len(), 0, reviews)
        }
        LndImportRecords::OpenChannels(rows) | LndImportRecords::ClosedChannels(rows) => {
            (rows.len(), 0, 0)
        }
        LndImportRecords::Transactions(rows) => transactions::preview(rows)?,
    })
}

pub(super) fn import_indexed(
    engine: &mut Engine,
    connection_id: ConnectionId,
    network: Network,
    rows: &[LndImportRow<'_>],
    kind: Indexed,
) -> Result<LndJsonImportReceipt, LndJsonImportError> {
    let converter = converter();
    let mut changed = false;
    let mut review_rows: usize = 0;
    for chunk in rows.chunks(CHECKPOINT_CHUNK) {
        let mut checkpoint = LndCheckpoint::new(connection_id, network);
        for item in chunk {
            let row = to_row(item);
            push_indexed(converter, kind, &row, &mut checkpoint, &mut review_rows);
        }
        let written = engine.store.write_lnd_checkpoint(&checkpoint)?;
        changed |= written.records > 0 || written.cursors > 0;
    }
    Ok(receipt(network, rows.len(), changed, 0, review_rows, None))
}

fn push_indexed(
    converter: Converter,
    kind: Indexed,
    row: &Row,
    checkpoint: &mut LndCheckpoint,
    review_rows: &mut usize,
) {
    match kind {
        Indexed::Invoice => {
            let entry = converter.invoice(row);
            if entry.payment_hash.is_none() {
                *review_rows = review_rows.saturating_add(1);
            }
            checkpoint.invoices.push(entry);
        }
        Indexed::Payment => {
            let entry = converter.payment(row);
            if entry.payment_hash.is_none() {
                *review_rows = review_rows.saturating_add(1);
            }
            checkpoint.payments.push(entry);
        }
        Indexed::Forward => {
            let entry = converter.forward(row);
            if entry.in_channel.is_none() {
                *review_rows = review_rows.saturating_add(1);
            }
            checkpoint.forwards.push(entry);
        }
    }
}

pub(super) fn import_channels(
    engine: &mut Engine,
    connection_id: ConnectionId,
    network: Network,
    state: LndChannelState,
    rows: &[ChannelSnapshotRecord<'_>],
    hydrate: Option<OnchainSourceId>,
) -> Result<LndJsonImportReceipt, LndJsonImportError> {
    let pushes = if state == LndChannelState::Closed {
        known_pushes(engine, connection_id)?
    } else {
        BTreeMap::new()
    };
    let converter = converter();
    let mut checkpoint = LndCheckpoint::new(connection_id, network);
    let mut channels = Vec::with_capacity(rows.len());
    for row in rows {
        let original = if state == LndChannelState::Open {
            row.canonical_open()?
        } else {
            row.original().to_vec()
        };
        if original.len() > MAX_RESPONSE_BYTES {
            return Err(clams_source::lnd_rest::DecodeError::PayloadTooLarge.into());
        }
        let source_id = row.source_id().as_str().to_owned();
        let push = pushes.get(&source_id).copied();
        channels.push(converter.channel(
            ChannelRow {
                original,
                source_id,
                outpoint: row.funding_outpoint(),
                short_channel_id: row.short_channel_id(),
            },
            push,
            state,
        ));
    }
    checkpoint.channels = Some(LndChannelSnapshot { state, channels });
    let written = engine.store.write_lnd_checkpoint(&checkpoint)?;
    let mut changed = written.records > 0 || written.cursors > 0;
    let chain_fill = hydrate
        .map(|source_id| {
            transactions::hydrate_with_source(engine, connection_id, network, source_id)
        })
        .transpose()?;
    if chain_fill.is_some_and(|fill| fill.committed > 0) {
        changed = true;
    }
    Ok(receipt(network, rows.len(), changed, 0, 0, chain_fill))
}

fn to_row(item: &LndImportRow<'_>) -> Row {
    Row {
        original: item.original.to_vec(),
        key: item.key,
    }
}
