#![doc = "Atomic offline Lightning CSV writes into the existing node archive."]

use super::chain_checkpoint::MAX_CHECKPOINT_ITEMS;
use super::checkpoint_transaction::{CheckpointTransaction, CheckpointWrite};
use super::cln_write::{write_chain_moves, write_channel_moves};
use super::limits::check_bound;
use super::lnd_validation::{check_row, validate_rows};
use super::lnd_write::{write_channel, write_forwards, write_invoices, write_payments};
use super::source_network::{stored_network, write_network};
use crate::api::StorageError;
use crate::codec::{connection_blob, map_sql_error};
use crate::{
    ClnMove, LndChannel, LndChannelState, LndForward, LndInvoice, LndPayment, LndRecordKind,
    SqliteReadView, SqliteStorage,
};
use bitcoin::{Network, Txid, hashes::Hash as _};
use clams_ledger::ConnectionId;
use rusqlite::params;
use std::collections::BTreeSet;

#[doc = "All mapped Lightning records in the current file for one Custom connection."]
#[derive(Debug, Default)]
pub struct LightningCsvRecords {
    #[doc = "Invoice upserts."]
    pub invoices: Vec<LndInvoice>,
    #[doc = "Outgoing payment upserts."]
    pub payments: Vec<LndPayment>,
    #[doc = "Forward upserts."]
    pub forwards: Vec<LndForward>,
    #[doc = "Channel upserts keyed by funding outpoint."]
    pub channels: Vec<(LndChannelState, LndChannel)>,
    #[doc = "Channel account movement observations."]
    pub channel_moves: Vec<ClnMove>,
    #[doc = "Chain account movement observations."]
    pub chain_moves: Vec<ClnMove>,
}

impl LightningCsvRecords {
    fn remove_omitted(
        &self,
        transaction: &rusqlite::Transaction<'_>,
        connection: [u8; 16],
    ) -> Result<usize, StorageError> {
        let invoices = self.invoices.iter().map(|row| row.provider_id.clone());
        let payments = self.payments.iter().map(|row| row.provider_id.clone());
        let forwards = self.forwards.iter().map(|row| row.provider_id.clone());
        let channels = self.channels.iter().map(|(_, row)| row.provider_id.clone());
        let channel_moves = self.channel_moves.iter().map(|row| row.provider_id.clone());
        let chain_moves = self.chain_moves.iter().map(|row| row.provider_id.clone());
        [
            (LndRecordKind::Invoices, invoices.collect()),
            (LndRecordKind::Payments, payments.collect()),
            (LndRecordKind::Forwards, forwards.collect()),
            (LndRecordKind::AllChannels, channels.collect()),
            (LndRecordKind::ChannelMoves, channel_moves.collect()),
            (LndRecordKind::ChainMoves, chain_moves.collect()),
        ]
        .into_iter()
        .map(|(kind, keep)| {
            super::chain_write::remove_unlisted(transaction, kind, connection, &keep)
        })
        .sum()
    }
}

impl SqliteStorage {
    #[doc = "Reads the Bitcoin network to which a Custom import is bound."]
    #[doc = "# Errors"]
    #[doc = "Returns malformed stored networks and database errors."]
    pub fn custom_import_network(&self, id: ConnectionId) -> Result<Option<Network>, StorageError> {
        stored_network(&self.connection, id)?
            .map(|label| {
                label.parse().map_err(StorageError::corrupt_because(
                    "invalid Custom import network",
                ))
            })
            .transpose()
    }

    #[doc = "Returns whether a Custom connection has imported any Lightning records."]
    #[doc = "# Errors"]
    #[doc = "Returns database errors."]
    pub fn has_lightning_csv_records(&self, id: ConnectionId) -> Result<bool, StorageError> {
        has_lightning_csv_records_on(&self.connection, id)
    }

    #[doc = "Returns the funding and closing transaction IDs reported by active mapped nodes on this network."]
    #[doc = "# Errors"]
    #[doc = "Returns malformed stored identities and SQLite failures."]
    pub fn lightning_csv_lifecycle_transactions(
        &self,
        network: &str,
    ) -> Result<BTreeSet<Txid>, StorageError> {
        let sql = |error| map_sql_error("reading Lightning CSV lifecycle anchors", error);
        let mut select = self.connection.prepare_cached(
            "SELECT l.funding_txid, l.closing_txid FROM ln_channels l JOIN connections c ON c.id=l.connection_id
             WHERE c.network=?1 AND c.state=1 AND c.kind='custom'",
        ).map_err(sql)?;
        let rows = select
            .query_map(params![network], |row| {
                Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Option<Vec<u8>>>(1)?))
            })
            .map_err(sql)?;
        let mut transactions = BTreeSet::new();
        for row in rows {
            let (funding, closing) = row.map_err(sql)?;
            for bytes in std::iter::once(funding).chain(closing) {
                let txid = Txid::from_slice(&bytes).map_err(StorageError::corrupt_because(
                    "invalid Lightning CSV lifecycle transaction identity",
                ))?;
                transactions.insert(txid);
            }
        }
        Ok(transactions)
    }

    #[doc = "Atomically replaces the connection's mapped Lightning records, removing omitted rows."]
    #[doc = "# Errors"]
    #[doc = "Rejects inactive or non-Custom connections, network changes, invalid records or database failures."]
    pub fn write_lightning_csv(
        &mut self,
        connection_id: ConnectionId,
        network: Network,
        records: &LightningCsvRecords,
    ) -> Result<CheckpointWrite, StorageError> {
        for (field, count) in [
            ("Lightning CSV invoices", records.invoices.len()),
            ("Lightning CSV payments", records.payments.len()),
            ("Lightning CSV forwards", records.forwards.len()),
            ("Lightning CSV channels", records.channels.len()),
            (
                "Lightning CSV channel movements",
                records.channel_moves.len(),
            ),
            ("Lightning CSV chain movements", records.chain_moves.len()),
        ] {
            check_bound(field, MAX_CHECKPOINT_ITEMS, count)?;
        }
        validate_rows(&records.invoices, &records.payments, &records.forwards)?;
        for (_, channel) in &records.channels {
            check_row(&channel.provider_id, &channel.record)?;
        }
        for movement in records.channel_moves.iter().chain(&records.chain_moves) {
            check_row(&movement.provider_id, &movement.record)?;
        }
        let mut writer = CheckpointTransaction::begin(
            &mut self.connection,
            "importing Lightning CSV",
            connection_id,
        )?;
        let transaction = writer.transaction();
        let connection = connection_blob(connection_id);
        let active: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM connections WHERE id=?1 AND kind='custom' AND state=1)",
            params![connection], |row| row.get(0)
        ).map_err(|error| map_sql_error("checking the Lightning CSV connection", error))?;
        if !active {
            return Err(StorageError::InvalidInput(
                "Lightning CSV requires an active Custom connection".into(),
            ));
        }
        let network = network.to_string();
        super::source_network::guard_import_network(transaction, connection_id, &network)?;
        let mut count = [
            records.remove_omitted(transaction, connection)?,
            write_invoices(transaction, connection_id, &records.invoices, -1)?,
            write_payments(transaction, connection_id, &records.payments, -1)?,
            write_forwards(transaction, connection_id, &records.forwards, -1)?,
            write_channel_moves(transaction, connection_id, &records.channel_moves, -1)?,
            write_chain_moves(transaction, connection_id, &records.chain_moves, -1)?,
        ]
        .into_iter()
        .fold(0, usize::saturating_add);
        for (state, channel) in &records.channels {
            count = count.saturating_add(write_channel(
                transaction,
                (&connection, -1),
                state.code(),
                channel,
            )?);
        }
        if count != 0 {
            write_network(transaction, connection_id, &network)?;
        }
        writer.record_rows(count);
        writer.commit()?;
        Ok(CheckpointWrite {
            records: count,
            cursors: 0,
        })
    }
}

impl SqliteReadView {
    #[doc = "Returns whether a connection already stores mapped Lightning CSV records."]
    #[doc = "# Errors"]
    #[doc = "Returns database errors."]
    pub fn has_lightning_csv_records(&self, id: ConnectionId) -> Result<bool, StorageError> {
        has_lightning_csv_records_on(&self.connection, id)
    }
}

fn has_lightning_csv_records_on(
    connection: &rusqlite::Connection,
    id: ConnectionId,
) -> Result<bool, StorageError> {
    connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM ln_invoices WHERE connection_id=?1
             UNION ALL SELECT 1 FROM ln_payments WHERE connection_id=?1
             UNION ALL SELECT 1 FROM ln_forwards WHERE connection_id=?1
             UNION ALL SELECT 1 FROM ln_channels WHERE connection_id=?1
             UNION ALL SELECT 1 FROM ln_channel_moves WHERE connection_id=?1
             UNION ALL SELECT 1 FROM ln_chain_moves WHERE connection_id=?1)",
            params![connection_blob(id)],
            |row| row.get(0),
        )
        .map_err(|error| map_sql_error("selecting mapped Lightning records", error))
}
