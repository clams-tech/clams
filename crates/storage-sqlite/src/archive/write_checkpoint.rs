#![doc = r" The write of a chain checkpoint."]

use crate::api::StorageError;
use clams_ledger::Revision;

use super::{
    chain_checkpoint::ChainCheckpoint, chain_validation::validate, chain_write::write_all,
    checkpoint_transaction::CheckpointTransaction,
};
use crate::SqliteStorage;

impl SqliteStorage {
    #[doc = "Commits one round of Bitcoin chain work atomically and returns the new root revision."]
    #[doc = ""]
    #[doc = "One `BEGIN IMMEDIATE`, one root revision bump, one bump of the connection's"]
    #[doc = "`data_revision`, one commit. Transactions already stored for the network are kept."]
    #[doc = "Writing the same checkpoint again changes no row contents."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects over-bound or malformed facts and unregistered connections before or during the"]
    #[doc = "write; any failure leaves every table unchanged. Content is never hashed or verified."]
    pub fn write_chain_checkpoint(
        &mut self,
        checkpoint: &ChainCheckpoint,
    ) -> Result<Revision, StorageError> {
        validate(checkpoint)?;
        let mut writer = CheckpointTransaction::begin(
            &mut self.connection,
            "writing chain checkpoint",
            checkpoint.connection_id,
        )?;
        let rows = write_all(writer.transaction(), checkpoint)?;
        writer.record_rows(rows);
        writer.commit()
    }
}
