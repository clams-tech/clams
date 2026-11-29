#![doc = r" The write of an LND checkpoint."]

use crate::api::StorageError;

use super::{
    HeaderSource,
    chain_validation::validate as validate_chain,
    chain_write::{write_cursors, write_records},
    checkpoint_transaction::{CheckpointTransaction, CheckpointWrite},
    full_pass::{clear_cursors, remove_unreturned, restamp_through},
    lnd_checkpoint::LndCheckpoint,
    lnd_validation::validate,
    lnd_write::{
        replace_channels, write_forwards, write_inputs, write_invoices, write_outputs,
        write_payments, write_wallet_rows,
    },
};
use crate::SqliteStorage;
use crate::codec::connection_blob;

impl SqliteStorage {
    #[doc = "Commits one round of LND work atomically and reports the rows it changed; when none changed nothing is committed and no revision advances."]
    #[doc = ""]
    #[doc = "A record whose stored columns already equal the node's answer is left untouched and does not"]
    #[doc = "advance the connection's `data_revision`. Wallet transactions, connection links and cursors commit in the same"]
    #[doc = "transaction, so a cursor never moves past records that were not stored."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects over-bound or malformed facts and unregistered connections; any failure leaves"]
    #[doc = "every table unchanged."]
    pub fn write_lnd_checkpoint(
        &mut self,
        checkpoint: &LndCheckpoint,
    ) -> Result<CheckpointWrite, StorageError> {
        validate_chain(&checkpoint.chain)?;
        validate(checkpoint)?;
        let connection_id = checkpoint.chain.connection_id;
        let mut writer = CheckpointTransaction::begin(
            &mut self.connection,
            "writing LND checkpoint",
            connection_id,
        )?;
        let transaction = writer.transaction();
        let restamp = restamp_through(checkpoint.chain.full_pass)?;
        let chain = write_records(transaction, &checkpoint.chain, HeaderSource::Sync)?;
        let invoices = write_invoices(transaction, connection_id, &checkpoint.invoices, restamp)?;
        let payments = write_payments(transaction, connection_id, &checkpoint.payments, restamp)?;
        let forwards = write_forwards(transaction, connection_id, &checkpoint.forwards, restamp)?;
        let outputs = write_outputs(transaction, connection_id, &checkpoint.outputs, restamp)?
            .saturating_add(write_inputs(
                transaction,
                connection_id,
                &checkpoint.inputs,
                restamp,
            )?)
            .saturating_add(write_wallet_rows(
                transaction,
                connection_id,
                &checkpoint.wallet,
                restamp,
            )?);
        let channels = checkpoint.channels.as_ref().map_or(Ok(0), |snapshot| {
            replace_channels(transaction, connection_id, snapshot, restamp)
        })?;
        let removed = remove_unreturned(
            transaction,
            connection_blob(connection_id),
            checkpoint.chain.full_pass,
        )?;
        let records = [
            chain, invoices, payments, forwards, outputs, channels, removed,
        ]
        .into_iter()
        .fold(0, usize::saturating_add);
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
        let mark = checkpoint.completion.as_ref().map_or(Ok(0), |mark| {
            write_cursors(transaction, connection_id, &[mark.entry()]).map(|_| 1)
        })?;
        let cursors = cursors.saturating_add(mark);
        if records > 0 || cursors > 0 {
            let network = checkpoint.chain.network.to_string();
            super::source_network::guard_import_network(transaction, connection_id, &network)?;
            super::source_network::write_network(transaction, connection_id, &network)?;
        }
        writer.record_rows(records.saturating_add(cursors));
        writer.commit()?;
        Ok(CheckpointWrite { records, cursors })
    }
}
