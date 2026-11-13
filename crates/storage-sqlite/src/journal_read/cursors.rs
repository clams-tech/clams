#![doc = r" Validation that page and report cursors belong to the current generation and query."]

use super::{
    Candidate, JournalPageCursor, JournalReportCursor, SqliteJournalRead, StorageError,
    map_sql_error, params,
};

struct CursorBinding<'a> {
    root_id: clams_ledger::Uuid,
    instance_epoch: clams_ledger::Generation,
    generation: clams_ledger::Generation,
    metadata_revision: clams_ledger::Revision,
    query_digest: &'a str,
}

impl<'a> From<&'a JournalPageCursor> for CursorBinding<'a> {
    fn from(cursor: &'a JournalPageCursor) -> Self {
        Self {
            root_id: cursor.root_id,
            instance_epoch: cursor.instance_epoch,
            generation: cursor.generation,
            metadata_revision: cursor.metadata_revision,
            query_digest: &cursor.query_digest,
        }
    }
}

impl<'a> From<&'a JournalReportCursor> for CursorBinding<'a> {
    fn from(cursor: &'a JournalReportCursor) -> Self {
        Self {
            root_id: cursor.root_id,
            instance_epoch: cursor.instance_epoch,
            generation: cursor.generation,
            metadata_revision: cursor.metadata_revision,
            query_digest: &cursor.query_digest,
        }
    }
}

impl SqliteJournalRead<'_> {
    fn binding_is_current(&self, binding: &CursorBinding<'_>, query_digest: &str) -> bool {
        binding.root_id == self.view.root.root_id
            && binding.instance_epoch == self.view.root.instance_epoch
            && binding.generation == self.generation
            && binding.metadata_revision == self.view.root.journal_metadata_revision
            && binding.query_digest == query_digest
    }

    pub(super) fn validate_cursor(
        &self,
        cursor: &JournalPageCursor,
        query_digest: &str,
    ) -> Result<(), StorageError> {
        if !self.binding_is_current(&CursorBinding::from(cursor), query_digest) {
            return Err(StorageError::stale_cursor("journals"));
        }
        let exists: bool = self.view.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM journals WHERE journal_id=?1 AND timestamp_seconds=?2 AND timestamp_nanos=?3 AND kind=?4)",
            params![cursor.journal_id, cursor.timestamp_seconds, cursor.timestamp_nanos, cursor.kind],
            |row| row.get(0),
        ).map_err(|error| map_sql_error("validating journal cursor key", error))?;
        if !exists {
            return Err(StorageError::stale_cursor("journals"));
        }
        Ok(())
    }

    pub(super) fn validate_report_cursor(
        &self,
        cursor: &JournalReportCursor,
        query_digest: &str,
    ) -> Result<(), StorageError> {
        if !self.binding_is_current(&CursorBinding::from(cursor), query_digest) {
            return Err(StorageError::stale_cursor("journal report"));
        }
        let exists: bool = self.view.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM journals WHERE journal_id=?1 AND timestamp_seconds=?2 AND timestamp_nanos=?3)",
            params![cursor.journal_id, cursor.timestamp_seconds, cursor.timestamp_nanos],
            |row| row.get(0),
        ).map_err(|error| map_sql_error("validating journal report cursor key", error))?;
        if !exists {
            return Err(StorageError::stale_cursor("journal report"));
        }
        Ok(())
    }

    pub(super) fn cursor(&self, candidate: &Candidate, query_digest: String) -> JournalPageCursor {
        JournalPageCursor {
            root_id: self.view.root.root_id,
            instance_epoch: self.view.root.instance_epoch,
            generation: self.generation,
            metadata_revision: self.view.root.journal_metadata_revision,
            query_digest,
            timestamp_seconds: candidate.seconds,
            timestamp_nanos: candidate.nanos,
            kind: candidate.kind.clone(),
            journal_id: candidate.id.clone(),
        }
    }
}
