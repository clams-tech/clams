#![doc = "Writes and resolves each transfer decision in one immediate transaction, rolling back dry runs."]

use clams_journal::decisions::TransferLinkStatus;
use clams_ledger::Uuid;
use rusqlite::params;

use super::{begin_write, bump_journal_metadata_revision, bump_revision};
use crate::codec::map_sql_error;
use crate::read::transfer_links;
use crate::{
    SqliteStorage,
    api::{
        StorageError,
        transfer_links::{TransferLink, TransferLinkOutcome},
    },
};

impl SqliteStorage {
    #[doc = "Inserts a correspondence after resolving its source lines under the write lock."]
    #[doc = "Exact endpoint repeats keep the stored identity and time, even while inactive."]
    #[doc = "A dry run executes the same transaction and rolls it back."]
    #[doc = "# Errors"]
    #[doc = "Rejects ineligible endpoints, reused endpoints or identities, revision overflow and SQLite failures without durable changes."]
    pub fn insert_transfer_link(
        &mut self,
        request: &TransferLink,
        dry_run: bool,
    ) -> Result<(TransferLinkOutcome, TransferLinkStatus), StorageError> {
        let transaction = begin_write(&mut self.connection, "inserting transfer link")?;
        if let Some(existing) = transfer_links::by_endpoint(&transaction, &request.from)? {
            if existing.from == request.from && existing.to == request.to {
                let status = transfer_links::resolve(&transaction, existing.clone())?.status;
                return Ok((TransferLinkOutcome::Unchanged(Some(existing)), status));
            }
            return Err(StorageError::InvalidInput(
                "transfer departure endpoint is already linked".to_owned(),
            ));
        }
        if transfer_links::by_endpoint(&transaction, &request.to)?.is_some() {
            return Err(StorageError::InvalidInput(
                "transfer arrival endpoint is already linked".to_owned(),
            ));
        }
        if transfer_links::by_id(&transaction, request.id)?.is_some() {
            return Err(StorageError::InvalidInput(
                "transfer link ID is already used".to_owned(),
            ));
        }
        transaction.execute("INSERT INTO transfer_links(id,from_journal,from_line,to_journal,to_line,asserted_seconds,asserted_nanos) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![request.id.as_bytes(), request.from.journal_id.as_str(), request.from.line_id.as_str(),
                request.to.journal_id.as_str(), request.to.line_id.as_str(), request.asserted_at.timestamp(),
                request.asserted_at.timestamp_subsec_nanos()])
            .map_err(|error| map_sql_error("inserting transfer link", error))?;
        let link = request.clone();
        let status = transfer_links::resolve(&transaction, link.clone())?.status;
        if let TransferLinkStatus::Inactive(reason) = status {
            return Err(StorageError::InvalidInput(reason.to_string()));
        }
        bump_revision(&transaction)?;
        bump_journal_metadata_revision(&transaction)?;
        if dry_run {
            transaction.rollback()
        } else {
            transaction.commit()
        }
        .map_err(|error| map_sql_error("finishing transfer link transaction", error))?;
        Ok((TransferLinkOutcome::Changed(link), status))
    }

    #[doc = "Deletes a retained correspondence without requiring its source endpoints; dry runs roll back."]
    #[doc = "# Errors"]
    #[doc = "Returns revision overflow or SQLite failures without durable changes."]
    pub fn delete_transfer_link(
        &mut self,
        id: Uuid,
        dry_run: bool,
    ) -> Result<TransferLinkOutcome, StorageError> {
        let transaction = begin_write(&mut self.connection, "deleting transfer link")?;
        let Some(link) = transfer_links::by_id(&transaction, id)? else {
            return Ok(TransferLinkOutcome::Unchanged(None));
        };
        transaction
            .execute(
                "DELETE FROM transfer_links WHERE id=?1",
                params![id.as_bytes()],
            )
            .map_err(|error| map_sql_error("deleting transfer link", error))?;
        bump_revision(&transaction)?;
        bump_journal_metadata_revision(&transaction)?;
        if dry_run {
            transaction.rollback()
        } else {
            transaction.commit()
        }
        .map_err(|error| map_sql_error("finishing transfer deletion", error))?;
        Ok(TransferLinkOutcome::Changed(link))
    }
}
