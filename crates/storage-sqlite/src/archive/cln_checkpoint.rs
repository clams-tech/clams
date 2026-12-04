#![doc = r" The CLN checkpoint value and its write."]

use crate::api::StorageError;
use bitcoin::Network;
use clams_ledger::ConnectionId;

use super::{
    HeaderSource,
    chain_checkpoint::{ChainCheckpoint, MAX_CHECKPOINT_ITEMS, SourceCursor},
    chain_validation::validate as validate_chain,
    chain_write::{write_cursors, write_records},
    checkpoint_transaction::{CheckpointTransaction, CheckpointWrite},
    cln_cursor::ClnSyncMark,
    cln_records::{ClnMove, ClnWalletOutput},
    cln_write::{replace_wallet_outputs, write_chain_moves, write_channel_moves},
    full_pass::{clear_cursors, remove_unreturned, restamp_through},
    limits::check_bound,
    lnd_records::{LndChannelSnapshot, LndForward, LndInvoice, LndPayment, LndWalletRow},
    lnd_validation::{check_row, validate_rows},
    lnd_write::{
        replace_channels, write_forwards, write_invoices, write_payments, write_wallet_rows,
    },
};
use crate::SqliteStorage;
use crate::codec::connection_blob;
use bitcoin::hashes::Hash as _;

#[doc = "Everything one round of Core Lightning work commits at once: records, snapshots and cursors."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClnCheckpoint {
    #[doc = "Wallet transactions (confirmed only), their connection links and the stream cursors."]
    pub chain: ChainCheckpoint,
    #[doc = "Invoices to insert or overwrite with the node's latest answer; a canceled answer removes the stored row."]
    pub invoices: Vec<LndInvoice>,
    #[doc = "Send-payment parts to insert or overwrite with the node's latest answer; a failed answer removes the stored row."]
    pub payments: Vec<LndPayment>,
    #[doc = "Forwards to insert or overwrite with the node's latest answer."]
    pub forwards: Vec<LndForward>,
    #[doc = "Channel movements to insert or overwrite."]
    pub channel_moves: Vec<ClnMove>,
    #[doc = "Chain movements to insert or overwrite."]
    pub chain_moves: Vec<ClnMove>,
    #[doc = "Raw `listtransactions` wallet rows to store in `ln_chain_moves` without colliding with `chain_moves`."]
    pub wallet: Vec<LndWalletRow>,
    #[doc = "A complete `listfunds` answer that replaces the stored wallet outputs."]
    pub wallet_outputs: Option<Vec<ClnWalletOutput>>,
    #[doc = "Complete channel snapshots; each replaces the stored rows of its state."]
    pub channels: Vec<LndChannelSnapshot>,
    #[doc = "The sync completion mark; stored only when this checkpoint changed a row or cursor or `completion_required` is set, and then it always counts as a change."]
    pub completion: Option<ClnSyncMark>,
    #[doc = "Whether the completion mark is a change even when nothing else in this checkpoint changed."]
    pub completion_required: bool,
}

impl ClnCheckpoint {
    #[doc = "Starts an empty checkpoint for `connection_id` on `network`."]
    #[must_use]
    pub const fn new(connection_id: ConnectionId, network: Network) -> Self {
        Self {
            chain: ChainCheckpoint::new(connection_id, network),
            invoices: Vec::new(),
            payments: Vec::new(),
            forwards: Vec::new(),
            channel_moves: Vec::new(),
            chain_moves: Vec::new(),
            wallet: Vec::new(),
            wallet_outputs: None,
            channels: Vec::new(),
            completion: None,
            completion_required: false,
        }
    }

    #[doc = "Adds the cursor entry that advances in the same commit as the records."]
    pub fn push_cursor(&mut self, cursor: SourceCursor) {
        self.chain.cursors.push(cursor);
    }
}

fn validate(checkpoint: &ClnCheckpoint) -> Result<(), StorageError> {
    validate_chain(&checkpoint.chain)?;
    validate_rows(
        &checkpoint.invoices,
        &checkpoint.payments,
        &checkpoint.forwards,
    )?;
    for (what, count) in [
        ("checkpoint invoices", checkpoint.invoices.len()),
        ("checkpoint payments", checkpoint.payments.len()),
        ("checkpoint forwards", checkpoint.forwards.len()),
        ("checkpoint channel moves", checkpoint.channel_moves.len()),
        ("checkpoint chain moves", checkpoint.chain_moves.len()),
        ("checkpoint wallet rows", checkpoint.wallet.len()),
        (
            "checkpoint wallet outputs",
            checkpoint.wallet_outputs.as_ref().map_or(0, Vec::len),
        ),
    ] {
        check_bound(what, MAX_CHECKPOINT_ITEMS, count)?;
    }
    for item in &checkpoint.wallet {
        check_row(item.txid.as_byte_array(), &item.record)?;
    }
    for item in checkpoint
        .channel_moves
        .iter()
        .chain(&checkpoint.chain_moves)
    {
        check_row(&item.provider_id, &item.record)?;
    }
    for snapshot in &checkpoint.channels {
        check_bound(
            "checkpoint channels",
            MAX_CHECKPOINT_ITEMS,
            snapshot.channels.len(),
        )?;
        for channel in &snapshot.channels {
            check_row(&channel.provider_id, &channel.record)?;
        }
    }
    Ok(())
}

#[doc = "Writes every record, wallet output and snapshot of `checkpoint` and returns the rows changed,"]
#[doc = "including the rows a finishing full resync removed."]
fn write_rows(
    transaction: &rusqlite::Transaction<'_>,
    checkpoint: &ClnCheckpoint,
) -> Result<usize, StorageError> {
    let connection_id = checkpoint.chain.connection_id;
    let restamp = restamp_through(checkpoint.chain.full_pass)?;
    let mut rows = [
        write_records(transaction, &checkpoint.chain, HeaderSource::Sync)?,
        write_invoices(transaction, connection_id, &checkpoint.invoices, restamp)?,
        write_payments(transaction, connection_id, &checkpoint.payments, restamp)?,
        write_forwards(transaction, connection_id, &checkpoint.forwards, restamp)?,
        write_channel_moves(
            transaction,
            connection_id,
            &checkpoint.channel_moves,
            restamp,
        )?,
        write_chain_moves(transaction, connection_id, &checkpoint.chain_moves, restamp)?,
        write_wallet_rows(transaction, connection_id, &checkpoint.wallet, restamp)?,
    ]
    .into_iter()
    .fold(0, usize::saturating_add);
    if let Some(outputs) = &checkpoint.wallet_outputs {
        rows = rows.saturating_add(replace_wallet_outputs(
            transaction,
            connection_id,
            outputs,
            restamp,
        )?);
    }
    for snapshot in &checkpoint.channels {
        rows = rows.saturating_add(replace_channels(
            transaction,
            connection_id,
            snapshot,
            restamp,
        )?);
    }
    Ok(rows.saturating_add(remove_unreturned(
        transaction,
        connection_blob(connection_id),
        checkpoint.chain.full_pass,
    )?))
}

impl SqliteStorage {
    #[doc = "Commits one round of Core Lightning work atomically and reports the rows it changed; when none changed nothing is committed and no revision advances."]
    #[doc = ""]
    #[doc = "A record whose stored columns already equal the node's answer is left untouched and does not"]
    #[doc = "advance the connection's `data_revision`. Wallet transactions, snapshots and cursors commit in the same transaction, so a"]
    #[doc = "cursor never moves past records that were not stored."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects over-bound or malformed facts and unregistered connections; any failure leaves"]
    #[doc = "every table unchanged."]
    pub fn write_cln_checkpoint(
        &mut self,
        checkpoint: &ClnCheckpoint,
    ) -> Result<CheckpointWrite, StorageError> {
        validate(checkpoint)?;
        let connection_id = checkpoint.chain.connection_id;
        let mut writer = CheckpointTransaction::begin(
            &mut self.connection,
            "writing Core Lightning checkpoint",
            connection_id,
        )?;
        let transaction = writer.transaction();
        let rows = write_rows(transaction, checkpoint)?;
        let cursors = clear_cursors(
            transaction,
            connection_blob(connection_id),
            checkpoint.chain.full_pass,
        )?
        .saturating_add(write_cursors(
            transaction,
            connection_id,
            &checkpoint.chain.cursors,
        )?);
        let changed = rows.saturating_add(cursors);
        let mark = match &checkpoint.completion {
            Some(mark) if changed > 0 || checkpoint.completion_required => {
                write_cursors(transaction, connection_id, &[mark.entry()])?;
                1
            }
            _ => 0,
        };
        let total = changed.saturating_add(mark);
        if total > 0 {
            let network = checkpoint.chain.network.to_string();
            super::source_network::guard_import_network(transaction, connection_id, &network)?;
            super::source_network::write_network(transaction, connection_id, &network)?;
        }
        writer.record_rows(total);
        writer.commit()?;
        Ok(CheckpointWrite {
            records: rows,
            cursors: cursors.saturating_add(mark),
        })
    }
}
