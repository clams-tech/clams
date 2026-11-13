#![doc = "Writes the generation row and its source contexts straight into the process transaction."]

use crate::api::{PublishedGeneration, StorageError};
use clams_journal::artifact::{ArtifactCoverage, SourceContext};
use rusqlite::{OptionalExtension as _, params};

use super::replace_units::reject_orphaned_adjustments;
use super::{checked_next, to_sql_u64};
use crate::codec::{connection_blob, coverage_name, map_sql_error};
use crate::read::{GENERATION_COLUMNS, row_generation};
use crate::{SqliteStorage, read_root};

impl SqliteStorage {
    #[doc = "Records the generation that covers the journals and issues now stored, inside the open process"]
    #[doc = "transaction: the root revision and chart revision as they stand, the stored totals, and"]
    #[doc = "the per-connection revisions and `contexts` the journals were built from."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when a saved account override names a posting line the journals lack, or a write fails."]
    pub fn write_generation(
        &self,
        code_version: &str,
        coverage: ArtifactCoverage,
        contexts: &[SourceContext],
    ) -> Result<PublishedGeneration, StorageError> {
        reject_orphaned_adjustments(&self.connection)?;
        let root = read_root(&self.connection)?;
        let active: Option<u64> = self
            .connection
            .query_row("SELECT MAX(generation) FROM generations", [], |row| {
                row.get(0)
            })
            .optional()
            .map_err(|error| map_sql_error("reading the current generation", error))?
            .flatten();
        let generation = checked_next(active.unwrap_or(0), "projection generation")?;
        let (journal_count, row_count) = self
            .connection
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(row_count), 0) FROM journals",
                [],
                |row| Ok((row.get::<_, u64>(0)?, row.get::<_, u64>(1)?)),
            )
            .map_err(|error| map_sql_error("counting the stored journals", error))?;
        let issue_count: u64 = self
            .connection
            .query_row("SELECT COUNT(*) FROM issues", [], |row| row.get(0))
            .map_err(|error| map_sql_error("counting the stored issues", error))?;
        self.connection
            .execute(
                "INSERT INTO generations(generation, covered_revision, chart_revision, code_version, coverage, issue_count, journal_count, row_count) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    to_sql_u64(generation, "projection generation")?,
                    to_sql_u64(root.data_revision.0, "covered revision")?,
                    root.chart_revision.0,
                    code_version,
                    coverage_name(coverage),
                    to_sql_u64(issue_count, "issue count")?,
                    to_sql_u64(journal_count, "journal count")?,
                    to_sql_u64(row_count, "journal row count")?,
                ],
            )
            .map_err(|error| map_sql_error("writing journal generation", error))?;
        self.record_generation_sources(contexts)?;
        self.connection
            .query_row(
                &format!("SELECT {GENERATION_COLUMNS} FROM generations WHERE generation = ?1"),
                params![to_sql_u64(generation, "projection generation")?],
                row_generation,
            )
            .map_err(|error| map_sql_error("reading the written generation", error))
    }

    fn record_generation_sources(&self, contexts: &[SourceContext]) -> Result<(), StorageError> {
        self.connection
            .execute("DELETE FROM generation_sources", [])
            .map_err(|error| map_sql_error("clearing generation sources", error))?;
        self.connection
            .execute(
                "INSERT INTO generation_sources(connection_id, data_revision, policy_revision, configuration_revision, active, network, included) \
                 SELECT c.id, c.data_revision, COALESCE(p.revision, 0), COALESCE(g.revision, 0), c.state = 1, NULL, 0 \
                 FROM connections c \
                 LEFT JOIN connection_policies p ON p.connection_id = c.id \
                 LEFT JOIN catalogue_connection_configurations g ON g.id = c.id AND g.deleted_at IS NULL",
                [],
            )
            .map_err(|error| map_sql_error("recording generation sources", error))?;
        let mut update = self
            .connection
            .prepare_cached(
                "UPDATE generation_sources SET network = ?2, included = ?3 WHERE connection_id = ?1",
            )
            .map_err(|error| map_sql_error("preparing generation source context", error))?;
        for context in contexts {
            update
                .execute(params![
                    connection_blob(context.connection_id).to_vec(),
                    context.network,
                    context.included
                ])
                .map_err(|error| map_sql_error("recording a generation source context", error))?;
        }
        Ok(())
    }
}
