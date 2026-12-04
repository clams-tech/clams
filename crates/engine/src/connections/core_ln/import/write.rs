#![doc = "Inspection and archive writes for offline Core Lightning JSON datasets."]

use bitcoin::Network;
use clams_ledger::ConnectionId;
use clams_source::cln_rest::{
    ClnImportIndexed, ClnImportOutpoint, ClnImportRecords, ClnImportTransaction,
};
use clams_source::movements::MovementKind;
use clams_storage_sqlite::{ClnCheckpoint, ClnWalletOutput, LndChannelState};

use super::super::archive::observations::source_limits;
use super::super::sync::convert::Converter;
use super::super::sync::decode::Row;
use super::super::sync::snapshots::{channel_snapshot, confirmed_transaction, record, wallet_row};
use super::{CHECKPOINT_CHUNK, CoreLnJsonImportError, CoreLnJsonImportReceipt};
use crate::Engine;

#[derive(Clone, Copy)]
pub(super) enum Stream {
    Invoice,
    Payment,
    Forward,
    ChannelMove,
    ChainMove,
}

fn converter() -> Converter {
    Converter {
        limits: source_limits(),
    }
}

pub(super) fn inspect_decoded(
    decoded: &ClnImportRecords<'_>,
) -> Result<(usize, usize, usize), CoreLnJsonImportError> {
    let converter = converter();
    Ok(match decoded {
        ClnImportRecords::Invoices(rows) => inspect_invoices(converter, rows),
        ClnImportRecords::Payments(rows) => inspect_payments(converter, rows),
        ClnImportRecords::Forwards { rows, skipped } => {
            let reviews = rows
                .iter()
                .filter(|row| converter.forward(&to_row(row)).in_channel.is_none())
                .count();
            (rows.len(), *skipped, reviews)
        }
        ClnImportRecords::ChannelMoves(rows) | ClnImportRecords::ChainMoves(rows) => {
            (rows.len(), 0, 0)
        }
        ClnImportRecords::OpenChannels(rows)
        | ClnImportRecords::ClosedChannels(rows)
        | ClnImportRecords::WalletOutputs(rows) => (rows.len(), 0, 0),
        ClnImportRecords::Transactions(rows) => inspect_transactions(rows)?,
    })
}

fn inspect_invoices(converter: Converter, rows: &[ClnImportIndexed<'_>]) -> (usize, usize, usize) {
    let mut records: usize = 0;
    let mut skipped: usize = 0;
    let mut reviews: usize = 0;
    for row in rows {
        match converter.invoice(&to_row(row)) {
            Some(entry) => {
                records = records.saturating_add(1);
                if entry.payment_hash.is_none() {
                    reviews = reviews.saturating_add(1);
                }
            }
            None => skipped = skipped.saturating_add(1),
        }
    }
    (records, skipped, reviews)
}

fn inspect_payments(converter: Converter, rows: &[ClnImportIndexed<'_>]) -> (usize, usize, usize) {
    let mut records: usize = 0;
    let mut skipped: usize = 0;
    let mut reviews: usize = 0;
    for row in rows {
        match converter.payment(&to_row(row)) {
            Some(entry) => {
                records = records.saturating_add(1);
                if entry.payment_hash.is_none() {
                    reviews = reviews.saturating_add(1);
                }
            }
            None => skipped = skipped.saturating_add(1),
        }
    }
    (records, skipped, reviews)
}

fn inspect_transactions(
    rows: &[ClnImportTransaction<'_>],
) -> Result<(usize, usize, usize), CoreLnJsonImportError> {
    let mut records: usize = 0;
    let mut skipped: usize = 0;
    for row in rows {
        if confirmed_transaction(row.original)?.is_some() {
            records = records.saturating_add(1);
        } else {
            skipped = skipped.saturating_add(1);
        }
    }
    Ok((records, skipped, 0))
}

pub(super) fn apply_decoded(
    engine: &mut Engine,
    connection_id: ConnectionId,
    network: Network,
    decoded: ClnImportRecords<'_>,
) -> Result<CoreLnJsonImportReceipt, CoreLnJsonImportError> {
    match decoded {
        ClnImportRecords::Invoices(rows) => {
            import_indexed(engine, connection_id, network, &rows, Stream::Invoice, 0)
        }
        ClnImportRecords::Payments(rows) => {
            import_indexed(engine, connection_id, network, &rows, Stream::Payment, 0)
        }
        ClnImportRecords::Forwards { rows, skipped } => import_indexed(
            engine,
            connection_id,
            network,
            &rows,
            Stream::Forward,
            skipped,
        ),
        ClnImportRecords::ChannelMoves(rows) => import_indexed(
            engine,
            connection_id,
            network,
            &rows,
            Stream::ChannelMove,
            0,
        ),
        ClnImportRecords::ChainMoves(rows) => {
            import_indexed(engine, connection_id, network, &rows, Stream::ChainMove, 0)
        }
        ClnImportRecords::OpenChannels(rows) => import_channels(
            engine,
            connection_id,
            network,
            LndChannelState::Open,
            "peer",
            &rows,
        ),
        ClnImportRecords::ClosedChannels(rows) => import_channels(
            engine,
            connection_id,
            network,
            LndChannelState::Closed,
            "closed",
            &rows,
        ),
        ClnImportRecords::WalletOutputs(rows) => {
            import_wallet_outputs(engine, connection_id, network, &rows)
        }
        ClnImportRecords::Transactions(rows) => {
            import_transactions(engine, connection_id, network, &rows)
        }
    }
}

pub(super) fn import_indexed(
    engine: &mut Engine,
    connection_id: ConnectionId,
    network: Network,
    rows: &[ClnImportIndexed<'_>],
    stream: Stream,
    initial_skipped: usize,
) -> Result<CoreLnJsonImportReceipt, CoreLnJsonImportError> {
    let converter = converter();
    let mut records: usize = 0;
    let mut skipped = initial_skipped;
    let mut review_rows: usize = 0;
    let mut changed = false;
    for chunk in rows.chunks(CHECKPOINT_CHUNK) {
        let mut checkpoint = ClnCheckpoint::new(connection_id, network);
        for item in chunk {
            let row = to_row(item);
            push_stream(
                converter,
                stream,
                &row,
                &mut checkpoint,
                &mut records,
                &mut skipped,
                &mut review_rows,
            );
        }
        let written = engine.store.write_cln_checkpoint(&checkpoint)?;
        changed |= written.records > 0 || written.cursors > 0;
    }
    Ok(CoreLnJsonImportReceipt {
        network,
        records,
        changed,
        skipped,
        review_rows,
    })
}

fn push_stream(
    converter: Converter,
    stream: Stream,
    row: &Row,
    checkpoint: &mut ClnCheckpoint,
    records: &mut usize,
    skipped: &mut usize,
    review_rows: &mut usize,
) {
    match stream {
        Stream::Invoice => match converter.invoice(row) {
            Some(entry) => {
                *records = records.saturating_add(1);
                if entry.payment_hash.is_none() {
                    *review_rows = review_rows.saturating_add(1);
                }
                checkpoint.invoices.push(entry);
            }
            None => *skipped = skipped.saturating_add(1),
        },
        Stream::Payment => match converter.payment(row) {
            Some(entry) => {
                *records = records.saturating_add(1);
                if entry.payment_hash.is_none() {
                    *review_rows = review_rows.saturating_add(1);
                }
                checkpoint.payments.push(entry);
            }
            None => *skipped = skipped.saturating_add(1),
        },
        Stream::Forward => {
            let entry = converter.forward(row);
            *records = records.saturating_add(1);
            if entry.in_channel.is_none() {
                *review_rows = review_rows.saturating_add(1);
            }
            checkpoint.forwards.push(entry);
        }
        Stream::ChannelMove => {
            *records = records.saturating_add(1);
            checkpoint
                .channel_moves
                .push(converter.movement(MovementKind::Channel, row));
        }
        Stream::ChainMove => {
            *records = records.saturating_add(1);
            checkpoint
                .chain_moves
                .push(converter.movement(MovementKind::Chain, row));
        }
    }
}

pub(super) fn import_channels(
    engine: &mut Engine,
    connection_id: ConnectionId,
    network: Network,
    state: LndChannelState,
    prefix: &str,
    rows: &[ClnImportOutpoint<'_>],
) -> Result<CoreLnJsonImportReceipt, CoreLnJsonImportError> {
    let mut checkpoint = ClnCheckpoint::new(connection_id, network);
    let pairs = rows
        .iter()
        .map(|row| (row.outpoint, row.original.to_vec()))
        .collect();
    checkpoint
        .channels
        .push(channel_snapshot(state, prefix, pairs));
    let written = engine.store.write_cln_checkpoint(&checkpoint)?;
    Ok(CoreLnJsonImportReceipt {
        network,
        records: rows.len(),
        changed: written.records > 0 || written.cursors > 0,
        skipped: 0,
        review_rows: 0,
    })
}

pub(super) fn import_wallet_outputs(
    engine: &mut Engine,
    connection_id: ConnectionId,
    network: Network,
    rows: &[ClnImportOutpoint<'_>],
) -> Result<CoreLnJsonImportReceipt, CoreLnJsonImportError> {
    let mut checkpoint = ClnCheckpoint::new(connection_id, network);
    checkpoint.wallet_outputs = Some(
        rows.iter()
            .map(|row| ClnWalletOutput {
                txid: row.outpoint.txid,
                vout: row.outpoint.vout,
                record: record(row.original.to_vec()),
            })
            .collect(),
    );
    let written = engine.store.write_cln_checkpoint(&checkpoint)?;
    Ok(CoreLnJsonImportReceipt {
        network,
        records: rows.len(),
        changed: written.records > 0 || written.cursors > 0,
        skipped: 0,
        review_rows: 0,
    })
}

pub(super) fn import_transactions(
    engine: &mut Engine,
    connection_id: ConnectionId,
    network: Network,
    rows: &[ClnImportTransaction<'_>],
) -> Result<CoreLnJsonImportReceipt, CoreLnJsonImportError> {
    let mut records: usize = 0;
    let mut skipped: usize = 0;
    let mut changed = false;
    for chunk in rows.chunks(CHECKPOINT_CHUNK) {
        let mut checkpoint = ClnCheckpoint::new(connection_id, network);
        for row in chunk {
            if let Some((chain, attached)) = confirmed_transaction(row.original)? {
                records = records.saturating_add(1);
                checkpoint
                    .wallet
                    .push(wallet_row(&chain, attached, row.original)?);
                checkpoint.chain.transactions.push(chain);
                checkpoint.chain.connection_transactions.push(attached);
            } else {
                skipped = skipped.saturating_add(1);
            }
        }
        if !checkpoint.chain.transactions.is_empty() {
            let written = engine.store.write_cln_checkpoint(&checkpoint)?;
            changed |= written.records > 0 || written.cursors > 0;
        }
    }
    Ok(CoreLnJsonImportReceipt {
        network,
        records,
        changed,
        skipped,
        review_rows: 0,
    })
}

fn to_row(item: &ClnImportIndexed<'_>) -> Row {
    Row {
        original: item.original.to_vec(),
        created_index: item.created_index,
        updated_index: item.updated_index,
    }
}
