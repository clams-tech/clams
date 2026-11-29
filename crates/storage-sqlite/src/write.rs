#![doc = r" The single writer: immediate write transactions and root revision bumps."]

use crate::api::{IntegrityReport, MetadataChangeSet, PreparedConnection, StorageError};
use clams_ledger::ConnectionId;
use clams_ledger::Revision;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use crate::codec::{connection_blob, map_sql_error};
use crate::read::connection_state_code;
use crate::{SqliteReadView, SqliteStorage, read_root};

pub(crate) mod connection;
mod cutover_allocations;
mod deletion;
mod event_tags;
mod generation;
mod integrity;
mod lot_designations;
mod metadata;
mod metadata_adjustments;
mod place_journals;
pub use place_journals::JournalWriteCache;
mod process_transaction;
mod prune_metadata;
mod replace_units;
pub(crate) use replace_units::metadata_reviews::collect_metadata_review_issues;
mod settings;
mod transaction;
mod transfer_links;
use transaction::finish_journal_metadata_write;
pub(crate) use transaction::{
    begin_scoped, begin_write, bump_chart_revision, bump_revision, checked_next, commit_traced,
    to_sql_u64,
};

impl SqliteStorage {
    #[doc = r" Inspects immutable root identity and current revisions."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns adapter access or corruption errors when root identity or counters cannot be read."]
    pub fn root_info(&self) -> Result<crate::api::RootInfo, StorageError> {
        read_root(&self.connection)
    }

    #[doc = r" Starts one consistent committed read view."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an adapter error if a repeatable committed read snapshot cannot be opened."]
    pub fn read_view(&self) -> Result<SqliteReadView, StorageError> {
        let view = SqliteReadView::open(&self.path, self.config, &self.readers)?;
        Ok(view)
    }
}
