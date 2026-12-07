#![doc = r" Writes of LND invoices, payments, forwards and channels."]

use crate::api::StorageError;
use bitcoin::hashes::Hash as _;
use clams_ledger::ConnectionId;
use rusqlite::{Transaction, params};

use super::lnd_htlc_write::{HtlcKind, remove_record, replace_htlcs};
use super::{
    chain_write::{each, remove_unlisted, run},
    lnd_records::{
        LndChannel, LndChannelSnapshot, LndForward, LndHtlc, LndInputAssertion, LndInvoice,
        LndOutputAssertion, LndPayment, LndRecordBytes, LndWalletRow,
    },
};
use crate::codec::connection_blob;
use crate::write::to_sql_u64;

pub(super) fn record_column(record: &LndRecordBytes) -> Vec<u8> {
    crate::codec::encode_record_blob(record.encoding, &record.bytes)
}

fn optional(value: Option<u64>, what: &'static str) -> Result<Option<i64>, StorageError> {
    value.map(|value| to_sql_u64(value, what)).transpose()
}

#[doc = "Upserts one invoice or payment with `upsert` and replaces its HTLC rows when it changed. When the"]
#[doc = "archive does not keep the record's state, removes its stored row and HTLC rows instead."]
fn write_record(
    transaction: &Transaction<'_>,
    (connection, kind): ([u8; 16], HtlcKind),
    (provider_id, htlcs, stored): (&[u8], &[LndHtlc], bool),
    upsert: impl FnOnce() -> Result<usize, StorageError>,
) -> Result<usize, StorageError> {
    if stored {
        let changed = upsert()?;
        replace_htlcs(
            transaction,
            (&connection, kind),
            provider_id,
            htlcs,
            changed,
        )
    } else {
        remove_record(transaction, kind.record_kind(), connection, provider_id)
    }
}

pub(super) fn write_invoices(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    invoices: &[LndInvoice],
    restamp: i64,
) -> Result<usize, StorageError> {
    let connection = connection_blob(connection_id);
    each(invoices, |item| {
        let row = (
            item.provider_id.as_slice(),
            item.htlcs.as_slice(),
            item.state.is_stored(),
        );
        write_record(transaction, (connection, HtlcKind::Invoice), row, || {
            upsert_invoice(transaction, (connection, restamp), item)
        })
    })
}

pub(super) fn write_payments(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    payments: &[LndPayment],
    restamp: i64,
) -> Result<usize, StorageError> {
    let connection = connection_blob(connection_id);
    each(payments, |item| {
        let row = (
            item.provider_id.as_slice(),
            item.htlcs.as_slice(),
            item.state.is_stored(),
        );
        write_record(transaction, (connection, HtlcKind::Payment), row, || {
            upsert_payment(transaction, (connection, restamp), item)
        })
    })
}

fn upsert_invoice(
    transaction: &Transaction<'_>,
    (connection, restamp): ([u8; 16], i64),
    item: &LndInvoice,
) -> Result<usize, StorageError> {
    run(
        transaction,
        "storing LND invoice",
        "INSERT INTO ln_invoices(connection_id, provider_id, payment_hash, state, amount_msat, received_msat, created_at, settled_at, provider_index, amp_set_id, amp_payment_address, record, revision) \
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, (SELECT data_revision + 1 FROM root_state WHERE singleton = 1)) \
             ON CONFLICT(connection_id, provider_id) DO UPDATE SET payment_hash = excluded.payment_hash, state = excluded.state, \
             amount_msat = excluded.amount_msat, received_msat = excluded.received_msat, created_at = excluded.created_at, \
             settled_at = excluded.settled_at, provider_index = excluded.provider_index, amp_set_id = excluded.amp_set_id, amp_payment_address = excluded.amp_payment_address, record = excluded.record, revision = excluded.revision \
              WHERE payment_hash IS NOT excluded.payment_hash OR state IS NOT excluded.state OR amount_msat IS NOT excluded.amount_msat OR received_msat IS NOT excluded.received_msat OR created_at IS NOT excluded.created_at OR settled_at IS NOT excluded.settled_at OR provider_index IS NOT excluded.provider_index OR amp_set_id IS NOT excluded.amp_set_id OR amp_payment_address IS NOT excluded.amp_payment_address OR record IS NOT excluded.record OR ln_invoices.revision <= ?13",
        params![
            connection,
            item.provider_id,
            item.payment_hash,
            item.state.code(),
            optional(item.amount_msat, "invoice amount")?,
            optional(item.received_msat, "invoice received amount")?,
            to_sql_u64(item.created_at, "invoice creation time")?,
            optional(item.settled_at, "invoice settlement time")?,
            to_sql_u64(item.add_index, "invoice add index")?,
            item.amp_set_id,
            item.amp_payment_address,
            record_column(&item.record),
            restamp
        ],
    )
}

fn upsert_payment(
    transaction: &Transaction<'_>,
    (connection, restamp): ([u8; 16], i64),
    item: &LndPayment,
) -> Result<usize, StorageError> {
    run(
        transaction,
        "storing LND payment",
        "INSERT INTO ln_payments(connection_id, provider_id, payment_hash, state, amount_msat, sent_msat, fee_msat, created_at, completed_at, provider_index, record, group_id, part_id, revision) \
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, (SELECT data_revision + 1 FROM root_state WHERE singleton = 1)) \
             ON CONFLICT(connection_id, provider_id) DO UPDATE SET group_id = excluded.group_id, part_id = excluded.part_id, payment_hash = excluded.payment_hash, state = excluded.state, \
             amount_msat = excluded.amount_msat, sent_msat = excluded.sent_msat, fee_msat = excluded.fee_msat, \
             created_at = excluded.created_at, completed_at = excluded.completed_at, provider_index = excluded.provider_index, record = excluded.record, revision = excluded.revision \
              WHERE group_id IS NOT excluded.group_id OR part_id IS NOT excluded.part_id OR payment_hash IS NOT excluded.payment_hash OR state IS NOT excluded.state OR amount_msat IS NOT excluded.amount_msat OR sent_msat IS NOT excluded.sent_msat OR fee_msat IS NOT excluded.fee_msat OR created_at IS NOT excluded.created_at OR completed_at IS NOT excluded.completed_at OR provider_index IS NOT excluded.provider_index OR record IS NOT excluded.record OR ln_payments.revision <= ?14",
        params![
            connection,
            item.provider_id,
            item.payment_hash,
            item.state.code(),
            optional(item.amount_msat, "payment amount")?,
            optional(item.sent_msat, "payment sent amount")?,
            optional(item.fee_msat, "payment fee")?,
            to_sql_u64(item.created_at, "payment creation time")?,
            optional(item.completed_at, "payment completion time")?,
            to_sql_u64(item.payment_index, "payment index")?,
            record_column(&item.record),
            item.group_id.map(u64::to_be_bytes),
            item.part_id.map(u64::to_be_bytes),
            restamp
        ],
    )
}

pub(super) fn write_forwards(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    forwards: &[LndForward],
    restamp: i64,
) -> Result<usize, StorageError> {
    let connection = connection_blob(connection_id);
    each(forwards, |item| {
        run(
            transaction,
            "storing LND forward",
            "INSERT INTO ln_forwards(connection_id, provider_id, state, in_channel, out_channel, in_msat, out_msat, fee_msat, received_at, resolved_at, provider_index, record, revision) \
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, (SELECT data_revision + 1 FROM root_state WHERE singleton = 1)) \
             ON CONFLICT(connection_id, provider_id) DO UPDATE SET state = excluded.state, in_channel = excluded.in_channel, out_channel = excluded.out_channel, \
             in_msat = excluded.in_msat, out_msat = excluded.out_msat, fee_msat = excluded.fee_msat, received_at = excluded.received_at, \
             resolved_at = excluded.resolved_at, provider_index = excluded.provider_index, record = excluded.record, revision = excluded.revision \
              WHERE state IS NOT excluded.state OR in_channel IS NOT excluded.in_channel OR out_channel IS NOT excluded.out_channel OR in_msat IS NOT excluded.in_msat OR out_msat IS NOT excluded.out_msat OR fee_msat IS NOT excluded.fee_msat OR received_at IS NOT excluded.received_at OR resolved_at IS NOT excluded.resolved_at OR provider_index IS NOT excluded.provider_index OR record IS NOT excluded.record OR ln_forwards.revision <= ?13",
            params![
                connection,
                item.provider_id,
                item.state.code(),
                item.in_channel,
                item.out_channel,
                to_sql_u64(item.in_msat, "forward incoming amount")?,
                optional(item.out_msat, "forward outgoing amount")?,
                optional(item.fee_msat, "forward fee")?,
                to_sql_u64(item.received_at, "forward receive time")?,
                optional(item.resolved_at, "forward resolve time")?,
                to_sql_u64(item.timestamp_ns, "forward timestamp")?,
                record_column(&item.record),
                restamp
            ],
        )
    })
}

pub(super) fn replace_channels(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    snapshot: &LndChannelSnapshot,
    restamp: i64,
) -> Result<usize, StorageError> {
    let connection = connection_blob(connection_id);
    let stored = each(&snapshot.channels, |item| {
        write_channel(
            transaction,
            (&connection, restamp),
            snapshot.state.code(),
            item,
        )
    })?;
    let keep = snapshot
        .channels
        .iter()
        .map(|item| item.provider_id.clone())
        .collect();
    let removed = remove_unlisted(
        transaction,
        super::LndRecordKind::Channels(snapshot.state),
        connection,
        &keep,
    )?;
    Ok(removed.saturating_add(stored))
}

pub(super) fn write_channel(
    transaction: &Transaction<'_>,
    (connection, restamp): (&[u8; 16], i64),
    state: i64,
    item: &LndChannel,
) -> Result<usize, StorageError> {
    run(
        transaction,
        "storing LND channel",
        "INSERT INTO ln_channels(connection_id, provider_id, state, funding_txid, funding_vout, capacity_sat, opened_height, closed_height, closing_txid, push_sat, channel_id, remote_node, record, revision) \
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, (SELECT data_revision + 1 FROM root_state WHERE singleton = 1)) \
         ON CONFLICT(connection_id, provider_id) DO UPDATE SET state = excluded.state, funding_txid = excluded.funding_txid, \
         funding_vout = excluded.funding_vout, capacity_sat = excluded.capacity_sat, opened_height = excluded.opened_height, \
         closed_height = excluded.closed_height, closing_txid = excluded.closing_txid, push_sat = excluded.push_sat, channel_id = excluded.channel_id, remote_node = excluded.remote_node, record = excluded.record, \
         revision = CASE WHEN state IS NOT excluded.state OR funding_txid IS NOT excluded.funding_txid OR funding_vout IS NOT excluded.funding_vout OR capacity_sat IS NOT excluded.capacity_sat OR opened_height IS NOT excluded.opened_height OR closed_height IS NOT excluded.closed_height OR closing_txid IS NOT excluded.closing_txid OR push_sat IS NOT excluded.push_sat OR channel_id IS NOT excluded.channel_id OR remote_node IS NOT excluded.remote_node OR ln_channels.revision <= ?14 THEN excluded.revision ELSE ln_channels.revision END \
          WHERE state IS NOT excluded.state OR funding_txid IS NOT excluded.funding_txid OR funding_vout IS NOT excluded.funding_vout OR capacity_sat IS NOT excluded.capacity_sat OR opened_height IS NOT excluded.opened_height OR closed_height IS NOT excluded.closed_height OR closing_txid IS NOT excluded.closing_txid OR push_sat IS NOT excluded.push_sat OR channel_id IS NOT excluded.channel_id OR remote_node IS NOT excluded.remote_node OR record IS NOT excluded.record OR ln_channels.revision <= ?14",
        params![
            connection,
            item.provider_id,
            state,
            item.funding_txid.to_byte_array(),
            item.funding_vout,
            optional(item.capacity_sat, "channel capacity")?,
            item.opened_height,
            item.closed_height,
            item.closing_txid.map(bitcoin::hashes::Hash::to_byte_array),
            optional(item.push_sat, "channel push")?,
            item.channel_id,
            item.remote_node,
            record_column(&item.record),
            restamp
        ],
    )
}

#[doc = "Row kinds of the wallet facts an LND checkpoint stores in `ln_chain_moves`."]
pub(super) const WALLET_ROW: i64 = 2;
pub(super) const OUTPUT_FOREIGN: i64 = 3;
pub(super) const OUTPUT_OWNED: i64 = 4;
pub(super) const INPUT_FOREIGN: i64 = 5;
pub(super) const INPUT_OWNED: i64 = 6;

#[doc = "Key-side byte of an output ownership row."]
pub(super) const OUTPUT_SIDE: u8 = 0;
#[doc = "Key-side byte of an input ownership row."]
pub(super) const INPUT_SIDE: u8 = 1;

#[doc = "Provider id of an ownership row: `txid || side || index` (big-endian), so key order is `(txid, index)` order within a side."]
pub(super) fn ownership_id(txid: [u8; 32], side: u8, index: u32) -> Vec<u8> {
    let mut provider_id = txid.to_vec();
    provider_id.push(side);
    provider_id.extend_from_slice(&index.to_be_bytes());
    provider_id
}

fn write_ownership(
    transaction: &Transaction<'_>,
    (connection, restamp): ([u8; 16], i64),
    (txid, provider_id, kind): ([u8; 32], Vec<u8>, i64),
    (index, height): (u32, u32),
) -> Result<usize, StorageError> {
    let empty_record = [clams_source::RecordEncoding::OpaqueBytes.tag()];
    run(
        transaction,
        "storing LND ownership assertion",
        "INSERT INTO ln_chain_moves(connection_id, provider_id, kind, credit_msat, debit_msat, txid, vout, height, occurred_at, record, revision) \
         VALUES(?1, ?2, ?3, 0, 0, ?4, ?5, ?6, 0, ?7, (SELECT data_revision + 1 FROM root_state WHERE singleton = 1)) \
         ON CONFLICT(connection_id, provider_id) DO UPDATE SET kind = excluded.kind, height = excluded.height, record = excluded.record, revision = excluded.revision \
          WHERE kind IS NOT excluded.kind OR height IS NOT excluded.height OR record IS NOT excluded.record OR ln_chain_moves.revision <= ?8",
        params![
            connection,
            provider_id,
            kind,
            txid,
            index,
            height,
            empty_record.as_slice(),
            restamp
        ],
    )
}

pub(super) fn write_outputs(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    outputs: &[LndOutputAssertion],
    restamp: i64,
) -> Result<usize, StorageError> {
    let connection = connection_blob(connection_id);
    each(outputs, |item| {
        let txid = item.txid.to_byte_array();
        let kind = if item.owned {
            OUTPUT_OWNED
        } else {
            OUTPUT_FOREIGN
        };
        write_ownership(
            transaction,
            (connection, restamp),
            (txid, ownership_id(txid, OUTPUT_SIDE, item.vout), kind),
            (item.vout, item.height),
        )
    })
}

pub(super) fn write_inputs(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    inputs: &[LndInputAssertion],
    restamp: i64,
) -> Result<usize, StorageError> {
    let connection = connection_blob(connection_id);
    each(inputs, |item| {
        let txid = item.txid.to_byte_array();
        let kind = if item.owned {
            INPUT_OWNED
        } else {
            INPUT_FOREIGN
        };
        write_ownership(
            transaction,
            (connection, restamp),
            (txid, ownership_id(txid, INPUT_SIDE, item.vin), kind),
            (item.vin, item.height),
        )
    })
}

pub(super) fn write_wallet_rows(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    rows: &[LndWalletRow],
    restamp: i64,
) -> Result<usize, StorageError> {
    let connection = connection_blob(connection_id);
    each(rows, |item| {
        let txid = item.txid.to_byte_array();
        run(
            transaction,
            "storing LND wallet row",
            "INSERT INTO ln_chain_moves(connection_id, provider_id, kind, credit_msat, debit_msat, txid, height, block_hash, occurred_at, record, revision) \
             VALUES(?1, ?2, ?3, 0, 0, ?2, ?4, ?5, ?6, ?7, (SELECT data_revision + 1 FROM root_state WHERE singleton = 1)) \
             ON CONFLICT(connection_id, provider_id) DO UPDATE SET height = excluded.height, block_hash = excluded.block_hash, \
             occurred_at = excluded.occurred_at, record = excluded.record, revision = excluded.revision \
              WHERE height IS NOT excluded.height OR block_hash IS NOT excluded.block_hash OR occurred_at IS NOT excluded.occurred_at OR record IS NOT excluded.record OR ln_chain_moves.revision <= ?8",
            params![
                connection,
                txid.to_vec(),
                WALLET_ROW,
                item.height,
                item.block_hash.map(|hash| hash.to_vec()),
                optional(item.timestamp, "wallet transaction time")?.unwrap_or(0),
                record_column(&item.record),
                restamp
            ],
        )
    })
}
