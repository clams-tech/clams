#![doc = "Places planned journals and unit issues directly into the journal tables inside the process transaction."]

use std::collections::HashMap;

use crate::api::StorageError;
use clams_journal::JournalEnvelope;
use clams_journal::artifact::{DirtyUnits, UnitIssue};
use clams_journal::frame::encoded_journal_frame_len;
use clams_ledger::Instrument;

use super::replace_units::{
    Unit, artifact, dirty, has_statement_heads, insert_journal, replace_unit_issues, unit_of,
};
use crate::SqliteStorage;
use crate::codec::map_sql_error;
use crate::journal::FRAME_LIMITS;
use crate::journal::rollups::{self, RollupKey};

#[doc = "Reusable lookup caches held across one journal build."]
#[derive(Default)]
pub struct JournalWriteCache {
    pub(super) lines: HashMap<String, i64>,
    pub(super) instruments: HashMap<Instrument, i64>,
    has_statements: Option<bool>,
    pub(super) daily_rollups: Option<HashMap<RollupKey, i128>>,
}

impl JournalWriteCache {
    #[doc = "Creates a cache that batches `posting_daily_totals` in memory for one flush at the end of a full build."]
    #[must_use]
    pub fn for_full_build() -> Self {
        Self {
            lines: HashMap::new(),
            instruments: HashMap::new(),
            has_statements: None,
            daily_rollups: Some(HashMap::new()),
        }
    }

    #[doc = "Creates a cache that accumulates `posting_daily_totals` deltas in memory for one batch apply at the end of an incremental build."]
    #[must_use]
    pub fn for_incremental_build() -> Self {
        Self::for_full_build()
    }
}

const JOURNAL_INDEXES: &str = include_str!("../journals_indexes.sql");

const INDEX_BUILD_CACHE_KIB: i64 = 64 * 1024;

const INDEX_BUILD_THREADS: i64 = 4;

impl SqliteStorage {
    #[doc = "Drops the secondary indexes of the journal tables so a full build inserts into bare tables."]
    #[doc = "Inside the process transaction, a failed build rolls the drop back."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a storage error when a drop fails."]
    pub fn drop_journal_indexes(&self) -> Result<(), StorageError> {
        self.connection
            .execute_batch("DROP INDEX IF EXISTS journals_origin")
            .map_err(|error| map_sql_error("dropping the redundant journal origin index", error))?;
        for statement in JOURNAL_INDEXES.split(';') {
            if let Some(name) = statement
                .split_whitespace()
                .skip_while(|word| *word != "INDEX")
                .nth(1)
            {
                self.connection
                    .execute_batch(&format!("DROP INDEX IF EXISTS {name}"))
                    .map_err(|error| map_sql_error("dropping a journal index", error))?;
            }
        }
        Ok(())
    }

    #[doc = "Builds the secondary indexes of the journal tables over the journals now stored. Each index is"]
    #[doc = "written in sorted order, so the page cache is shrunk while it builds: SQLite sizes its sort"]
    #[doc = "buffer by the cache, and the full-size buffer cost hundreds of megabytes at a million journals."]
    #[doc = "The sorts run on a fixed number of worker threads."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a storage error when the build fails."]
    pub fn create_journal_indexes(&self) -> Result<(), StorageError> {
        let cache: i64 = self
            .connection
            .pragma_query_value(None, "cache_size", |row| row.get(0))
            .map_err(|error| map_sql_error("reading the page cache size", error))?;
        self.connection
            .pragma_update(None, "cache_size", -INDEX_BUILD_CACHE_KIB)
            .and_then(|()| {
                self.connection
                    .pragma_update(None, "threads", INDEX_BUILD_THREADS)
            })
            .map_err(|error| map_sql_error("configuring the index build", error))?;
        let built = self
            .connection
            .execute_batch(JOURNAL_INDEXES)
            .map_err(|error| map_sql_error("building the journal indexes", error));
        let restored = self
            .connection
            .pragma_update(None, "cache_size", cache)
            .and_then(|()| self.connection.pragma_update(None, "threads", 0))
            .and_then(|()| self.connection.execute_batch("PRAGMA optimize"))
            .map_err(|error| map_sql_error("restoring the index build settings", error));
        built.and(restored)
    }

    #[doc = "Deletes every stored journal and posting, so a full build can place its journals one by one."]
    #[doc = "Instruments stay, so their keys survive the rebuild, except those of deleted connections."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a storage error when a delete fails."]
    pub fn clear_journals(&self) -> Result<(), StorageError> {
        self.connection
            .execute_batch(
                "DELETE FROM posting_daily_totals; DELETE FROM postings; DELETE FROM posting_lines; DELETE FROM journals;",
            )
            .map_err(|error| map_sql_error("clearing journals for replacement", error))?;
        super::deletion::release_instruments(&self.connection)
    }

    #[doc = "Flushes batched full-build daily posting totals from `cache` into `posting_daily_totals`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a storage error when writing the rollup rows fails."]
    pub fn flush_posting_daily_totals(
        &self,
        cache: &mut JournalWriteCache,
    ) -> Result<(), StorageError> {
        if let Some(totals) = cache.daily_rollups.as_mut() {
            rollups::insert_fresh(&self.connection, totals)?;
            totals.clear();
        }
        Ok(())
    }

    #[doc = "Applies batched incremental daily posting deltas from `cache` to `posting_daily_totals`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a storage error when applying the rollup deltas fails."]
    pub fn apply_posting_daily_totals(
        &self,
        cache: &mut JournalWriteCache,
    ) -> Result<(), StorageError> {
        if let Some(deltas) = cache.daily_rollups.as_mut() {
            rollups::apply_deltas(&self.connection, deltas)?;
            deltas.clear();
        }
        Ok(())
    }

    #[doc = "Deletes every stored journal and posting of the dirty units."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a storage error when a delete fails."]
    pub fn delete_dirty_journals(&self, dirty: &DirtyUnits) -> Result<(), StorageError> {
        dirty::delete_units(&self.connection, dirty)
    }

    #[doc = "Inserts one planned journal with its postings. With `dirty` set, a journal outside the dirty units is"]
    #[doc = "not inserted. Returns whether the journal was inserted. A journal id that is already stored is an error."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns an error when the journal exceeds the frame limits or the insert fails."]
    pub fn place_journal(
        &self,
        envelope: &JournalEnvelope,
        dirty: Option<&DirtyUnits>,
    ) -> Result<bool, StorageError> {
        self.place_journal_cached(envelope, None, dirty, &mut JournalWriteCache::default())
    }

    #[doc = "Inserts one planned journal, reusing posting line keys remembered in `lines`."]
    #[doc = ""]
    #[doc = "A line id is stored in `lines` only when that line already existed. Pass an empty map"]
    #[doc = "after deleting posting lines. `unit` supplies the source unit when known; otherwise it is derived."]
    #[doc = "With `dirty` set, a journal outside the dirty units is"]
    #[doc = "not inserted. Returns whether the journal was inserted."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns an error when the journal exceeds the frame limits or the insert fails."]
    pub fn place_journal_lines(
        &self,
        envelope: &JournalEnvelope,
        unit: Option<(i64, &[u8])>,
        dirty: Option<&DirtyUnits>,
        lines: &mut HashMap<String, i64>,
    ) -> Result<bool, StorageError> {
        let mut cache = JournalWriteCache {
            lines: std::mem::take(lines),
            instruments: HashMap::new(),
            has_statements: None,
            daily_rollups: None,
        };
        let result = self.place_journal_cached(envelope, unit, dirty, &mut cache);
        *lines = cache.lines;
        result
    }

    #[doc = "Inserts one planned journal, reusing posting line, instrument and statement-presence caches across a build."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns an error when the journal exceeds the frame limits or the insert fails."]
    pub fn place_journal_cached(
        &self,
        envelope: &JournalEnvelope,
        unit: Option<(i64, &[u8])>,
        dirty: Option<&DirtyUnits>,
        cache: &mut JournalWriteCache,
    ) -> Result<bool, StorageError> {
        self.place_journal_linked(envelope, unit, None, dirty, cache)
    }

    #[doc = "Inserts one planned journal with an optional correlation `link_key`, reusing build caches."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns an error when the journal exceeds the frame limits or the insert fails."]
    pub fn place_journal_linked(
        &self,
        envelope: &JournalEnvelope,
        unit: Option<(i64, &[u8])>,
        link_key: Option<&[u8]>,
        dirty: Option<&DirtyUnits>,
        cache: &mut JournalWriteCache,
    ) -> Result<bool, StorageError> {
        let encoded_bytes =
            encoded_journal_frame_len(envelope, FRAME_LIMITS).map_err(|e| artifact(&e))?;
        let unit = if let Some((kind, key)) = unit {
            Unit {
                kind,
                key: key.to_vec(),
            }
        } else {
            let has_statements = if let Some(known) = cache.has_statements {
                known
            } else {
                let known = has_statement_heads(&self.connection)?;
                cache.has_statements = Some(known);
                known
            };
            unit_of(&self.connection, envelope, has_statements)?
        };
        if dirty.is_some_and(|units| !dirty::contains(units, envelope, &unit)) {
            return Ok(false);
        }
        insert_journal(
            &self.connection,
            cache,
            envelope,
            encoded_bytes,
            &unit,
            link_key,
        )?;
        Ok(true)
    }

    #[doc = "Replaces the stored unit issues with `issues`: all of them without `dirty`, otherwise only those of the"]
    #[doc = "dirty units. Rejects the result when a saved account override names a posting line the journals lack."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a storage error when a write fails."]
    pub fn place_unit_issues(
        &self,
        issues: &[UnitIssue],
        dirty: Option<&DirtyUnits>,
    ) -> Result<(), StorageError> {
        replace_unit_issues(&self.connection, issues, dirty)
    }
}
