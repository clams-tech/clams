#![doc = "The stored journals a set of dirty units selects, held in the session temp table `dirty_journals`."]

use crate::api::StorageError;
use clams_journal::artifact::DirtyUnits;
use rusqlite::params;

use crate::codec::map_sql_error;

#[doc = "Fills the temp table `dirty_journals` with the key of every stored journal of a dirty unit or a dirty network."]
pub(crate) fn mark(
    transaction: &rusqlite::Connection,
    dirty: &DirtyUnits,
) -> Result<(), StorageError> {
    transaction
        .execute_batch(
            "CREATE TEMP TABLE IF NOT EXISTS dirty_units(unit_kind INTEGER NOT NULL, unit_key BLOB NOT NULL, PRIMARY KEY(unit_kind,unit_key)) WITHOUT ROWID; \
             CREATE TEMP TABLE IF NOT EXISTS dirty_journals(journal_key INTEGER PRIMARY KEY); \
             DELETE FROM dirty_units; DELETE FROM dirty_journals;",
        )
        .map_err(|error| map_sql_error("preparing dirty units", error))?;
    let mut insert = transaction
        .prepare_cached("INSERT OR IGNORE INTO dirty_units(unit_kind,unit_key) VALUES(?1,?2)")
        .map_err(|error| map_sql_error("preparing dirty unit insert", error))?;
    for (kind, key) in &dirty.units {
        insert
            .execute(params![kind, key])
            .map_err(|error| map_sql_error("recording a dirty unit", error))?;
    }
    transaction
        .execute(
            "INSERT INTO dirty_journals(journal_key) SELECT j.journal_key FROM dirty_units d CROSS JOIN journals j ON j.unit_kind = d.unit_kind AND substr(j.unit_key,-16) = substr(d.unit_key,-16) AND j.unit_key = d.unit_key",
            [],
        )
        .map_err(|error| map_sql_error("finding the journals of dirty units", error))?;
    for network in &dirty.networks {
        let prefix = format!("ce:v1:{network}:onchain-transaction:");
        transaction
            .execute(
                "INSERT OR IGNORE INTO dirty_journals(journal_key) SELECT journal_key FROM journals WHERE canonical_entity_id >= ?1 AND canonical_entity_id < ?1 || char(127) AND canonical_kind = 'onchain-transaction'",
                params![prefix],
            )
            .map_err(|error| map_sql_error("finding the journals of a dirty network", error))?;
    }
    Ok(())
}

#[doc = "Drops the temp tables `mark` filled."]
pub(crate) fn clear(transaction: &rusqlite::Connection) -> Result<(), StorageError> {
    transaction
        .execute_batch("DROP TABLE IF EXISTS dirty_journals; DROP TABLE IF EXISTS dirty_units;")
        .map_err(|error| map_sql_error("dropping dirty units", error))
}
