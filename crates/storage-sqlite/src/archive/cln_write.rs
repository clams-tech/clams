#![doc = r" Writes of CLN moves and wallet outputs."]

use crate::api::StorageError;
use bitcoin::hashes::Hash as _;
use clams_ledger::ConnectionId;
use rusqlite::{Transaction, params};

use super::{
    chain_write::{each, remove_unlisted, run},
    cln_records::{ClnMove, ClnWalletOutput},
    lnd_write::record_column,
};
use crate::codec::connection_blob;
use crate::write::to_sql_u64;

const MOVE_KIND: i64 = 0;
const WALLET_OUTPUT_KIND: i64 = 1;

pub(super) fn write_channel_moves(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    moves: &[ClnMove],
    restamp: i64,
) -> Result<usize, StorageError> {
    let connection = connection_blob(connection_id);
    each(moves, |item| {
        run(
            transaction,
            "storing Core Lightning channel movement",
            "INSERT INTO ln_channel_moves(connection_id, provider_id, kind, credit_msat, debit_msat, occurred_at, provider_index, record, channel_id, payment_hash, group_id, part_id, revision) \
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, (SELECT data_revision + 1 FROM root_state WHERE singleton = 1)) \
             ON CONFLICT(connection_id, provider_id) DO UPDATE SET group_id = excluded.group_id, part_id = excluded.part_id, credit_msat = excluded.credit_msat, \
             debit_msat = excluded.debit_msat, occurred_at = excluded.occurred_at, \
             provider_index = excluded.provider_index, record = excluded.record, channel_id = excluded.channel_id, payment_hash = excluded.payment_hash, revision = excluded.revision \
              WHERE group_id IS NOT excluded.group_id OR part_id IS NOT excluded.part_id OR channel_id IS NOT excluded.channel_id OR payment_hash IS NOT excluded.payment_hash OR credit_msat IS NOT excluded.credit_msat OR debit_msat IS NOT excluded.debit_msat OR occurred_at IS NOT excluded.occurred_at OR provider_index IS NOT excluded.provider_index OR record IS NOT excluded.record OR ln_channel_moves.revision <= ?13",
            params![
                connection,
                item.provider_id,
                MOVE_KIND,
                to_sql_u64(item.credit_msat, "movement credit")?,
                to_sql_u64(item.debit_msat, "movement debit")?,
                to_sql_u64(item.occurred_at, "movement time")?,
                to_sql_u64(item.created_index, "movement index")?,
                record_column(&item.record),
                item.channel_id,
                item.payment_hash.as_ref().map(<[u8; 32]>::as_slice),
                item.group_id.map(u64::to_be_bytes),
                item.part_id.map(u64::to_be_bytes),
                restamp
            ],
        )
    })
}

pub(super) fn write_chain_moves(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    moves: &[ClnMove],
    restamp: i64,
) -> Result<usize, StorageError> {
    let connection = connection_blob(connection_id);
    each(moves, |item| {
        run(
            transaction,
            "storing Core Lightning chain movement",
            "INSERT INTO ln_chain_moves(connection_id, provider_id, kind, credit_msat, debit_msat, txid, vout, height, occurred_at, provider_index, record, revision) \
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, (SELECT data_revision + 1 FROM root_state WHERE singleton = 1)) \
             ON CONFLICT(connection_id, provider_id) DO UPDATE SET credit_msat = excluded.credit_msat, \
             debit_msat = excluded.debit_msat, txid = excluded.txid, vout = excluded.vout, height = excluded.height, \
             occurred_at = excluded.occurred_at, provider_index = excluded.provider_index, record = excluded.record, revision = excluded.revision \
              WHERE credit_msat IS NOT excluded.credit_msat OR debit_msat IS NOT excluded.debit_msat OR txid IS NOT excluded.txid OR vout IS NOT excluded.vout OR height IS NOT excluded.height OR occurred_at IS NOT excluded.occurred_at OR provider_index IS NOT excluded.provider_index OR record IS NOT excluded.record OR ln_chain_moves.revision <= ?12",
            params![
                connection,
                item.provider_id,
                MOVE_KIND,
                to_sql_u64(item.credit_msat, "movement credit")?,
                to_sql_u64(item.debit_msat, "movement debit")?,
                item.outpoint.map(|(txid, _)| txid.to_byte_array()),
                item.outpoint.map(|(_, vout)| vout),
                item.height,
                to_sql_u64(item.occurred_at, "movement time")?,
                to_sql_u64(item.created_index, "movement index")?,
                record_column(&item.record),
                restamp
            ],
        )
    })
}

pub(super) fn replace_wallet_outputs(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    outputs: &[ClnWalletOutput],
    restamp: i64,
) -> Result<usize, StorageError> {
    let connection = connection_blob(connection_id);
    let stored = each(outputs, |item| {
        let txid = item.txid.to_byte_array();
        run(
            transaction,
            "storing Core Lightning wallet output",
            "INSERT INTO ln_chain_moves(connection_id, provider_id, kind, credit_msat, debit_msat, txid, vout, occurred_at, record, revision) \
             VALUES(?1, ?2, ?3, 0, 0, ?4, ?5, 0, ?6, (SELECT data_revision + 1 FROM root_state WHERE singleton = 1)) \
             ON CONFLICT(connection_id, provider_id) DO UPDATE SET txid = excluded.txid, vout = excluded.vout, record = excluded.record, revision = excluded.revision \
              WHERE txid IS NOT excluded.txid OR vout IS NOT excluded.vout OR record IS NOT excluded.record OR ln_chain_moves.revision <= ?7",
            params![
                connection,
                output_id(item),
                WALLET_OUTPUT_KIND,
                txid,
                item.vout,
                record_column(&item.record),
                restamp
            ],
        )
    })?;
    let keep = outputs.iter().map(output_id).collect();
    let removed = remove_unlisted(
        transaction,
        ("ln_chain_moves", "kind"),
        (connection, WALLET_OUTPUT_KIND),
        &keep,
    )?;
    Ok(removed.saturating_add(stored))
}

fn output_id(output: &ClnWalletOutput) -> Vec<u8> {
    let mut provider_id = b"output:".to_vec();
    provider_id.extend_from_slice(&output.txid.to_byte_array());
    provider_id.extend_from_slice(&output.vout.to_be_bytes());
    provider_id
}
