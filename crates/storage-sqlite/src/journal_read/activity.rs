#![doc = "The first and last journal instants of one connection's postings."]

use clams_ledger::{ConnectionId, DateTime, Utc};
use rusqlite::{OptionalExtension as _, types::Value};

use super::SqliteJournalRead;
use crate::api::StorageError;
use crate::codec::{connection_blob, map_sql_error};
use crate::journal_members::{MemberColumn, MemberWalk, member_driver};

#[doc = "The earliest and latest journal timestamps of one connection."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActivitySpan {
    #[doc = "Timestamp of the earliest journal."]
    pub first: DateTime<Utc>,
    #[doc = "Timestamp of the latest journal."]
    pub last: DateTime<Utc>,
}

impl SqliteJournalRead<'_> {
    #[doc = "Returns the timestamps of the earliest and latest published journals in the book,"]
    #[doc = "or none when the generation has no journals."]
    #[doc = "# Errors"]
    #[doc = "Returns an invalid stored timestamp or SQLite failures."]
    pub fn activity_span(&self) -> Result<Option<ActivitySpan>, StorageError> {
        let first = self.book_edge("ASC")?;
        let last = self.book_edge("DESC")?;
        Ok(first
            .zip(last)
            .map(|(first, last)| ActivitySpan { first, last }))
    }

    fn book_edge(&self, direction: &str) -> Result<Option<DateTime<Utc>>, StorageError> {
        let operation = "reading the book's journal time range";
        let edge = self
            .view
            .connection
            .query_row(
                &format!(
                    "SELECT timestamp_seconds,timestamp_nanos FROM journals \
                     ORDER BY timestamp_seconds {direction},timestamp_nanos {direction} LIMIT 1"
                ),
                [],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )
            .optional()
            .map_err(|error| map_sql_error(operation, error))?;
        edge.map(|(seconds, nanos)| {
            let nanos = u32::try_from(nanos).map_err(StorageError::corrupt_because(
                "journal timestamp nanoseconds are invalid",
            ))?;
            DateTime::from_timestamp(seconds, nanos)
                .ok_or_else(|| StorageError::Corruption("journal timestamp is invalid".to_owned()))
        })
        .transpose()
    }

    #[doc = "Returns the timestamps of the earliest and latest journals with a posting from"]
    #[doc = "`connection`, or none when it has no journals."]
    #[doc = "# Errors"]
    #[doc = "Returns an invalid stored timestamp or SQLite failures."]
    pub fn connection_activity_span(
        &self,
        connection: ConnectionId,
    ) -> Result<Option<ActivitySpan>, StorageError> {
        let first = self.connection_edge(connection, "ASC")?;
        let last = self.connection_edge(connection, "DESC")?;
        Ok(first
            .zip(last)
            .map(|(first, last)| ActivitySpan { first, last }))
    }

    fn connection_edge(
        &self,
        connection: ConnectionId,
        direction: &str,
    ) -> Result<Option<DateTime<Utc>>, StorageError> {
        let operation = "reading a connection's journal time range";
        let mut values = Vec::<Value>::new();
        let driver = member_driver(
            MemberColumn::Connection,
            connection_blob(connection),
            MemberWalk::Postings,
            &mut values,
        );
        let edge = self
            .view
            .connection
            .query_row(
                &format!(
                    "SELECT j.timestamp_seconds,j.timestamp_nanos FROM {driver} \
                     ORDER BY j.timestamp_seconds {direction},j.timestamp_nanos {direction} LIMIT 1"
                ),
                rusqlite::params_from_iter(values),
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )
            .optional()
            .map_err(|error| map_sql_error(operation, error))?;
        edge.map(|(seconds, nanos)| {
            let nanos = u32::try_from(nanos).map_err(StorageError::corrupt_because(
                "journal timestamp nanoseconds are invalid",
            ))?;
            DateTime::from_timestamp(seconds, nanos)
                .ok_or_else(|| StorageError::Corruption("journal timestamp is invalid".to_owned()))
        })
        .transpose()
    }
}
