#![doc = "Per-file statement archive rollback in one immediate transaction."]

use clams_ledger::ConnectionId;
use rusqlite::{Connection, OptionalExtension as _, Transaction, params};

use super::{sql, valid_archive_key};
use crate::SqliteStorage;
use crate::api::statement::StatementDeleteOutcome;
use crate::api::{StorageError, WriteMode, checked_size_u64};
use crate::codec::{connection_blob, map_sql_error};
use crate::write::{begin_write, bump_revision, to_sql_u64};

const NON_ROLLBACKABLE_SOURCES: [&str; 2] = ["onchain-csv-v1", "liquid-csv-v1"];

impl SqliteStorage {
    #[doc = "Rolls back the newest statement archive on `wallet` in one immediate transaction."]
    #[doc = "Reverts superseded event heads to their latest earlier revision, deletes sole-source"]
    #[doc = "events, rows and file bytes, releases unused source reservations, clears `Custom`"]
    #[doc = "network bindings when empty, and stamps both `data_revision` and `removal_revision`."]
    #[doc = "[`WriteMode::DryRun`] executes all checks and writes inside the transaction and rolls back."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns missing-dependency when `wallet` does not exist, rejects non-rollbackable"]
    #[doc = "native-chain CSV archives (`onchain-csv-v1`, `liquid-csv-v1`), rejects archives that are"]
    #[doc = "not the newest import on `wallet`, and propagates SQLite errors."]
    pub fn delete_statement_archive(
        &mut self,
        wallet: ConnectionId,
        archive_id: &str,
        mode: WriteMode,
    ) -> Result<StatementDeleteOutcome, StorageError> {
        valid_archive_key(archive_id)?;
        let transaction = begin_write(&mut self.connection, "deleting statement archive")?;
        let outcome = stage_delete(&transaction, wallet, archive_id)?;
        if matches!(mode, WriteMode::Apply) && outcome.changed {
            transaction
                .commit()
                .map_err(|error| map_sql_error("committing statement archive deletion", error))?;
        } else {
            transaction
                .rollback()
                .map_err(|error| map_sql_error("rolling back statement archive deletion", error))?;
        }
        Ok(outcome)
    }
}

fn stage_delete(
    transaction: &Transaction<'_>,
    wallet: ConnectionId,
    archive_id: &str,
) -> Result<StatementDeleteOutcome, StorageError> {
    let wallet_blob = connection_blob(wallet);
    let kind: Option<String> = transaction
        .query_row(
            "SELECT kind FROM connections WHERE id = ?1",
            params![wallet_blob],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql)?;
    let Some(kind) = kind else {
        return Err(StorageError::MissingDependency(format!(
            "connection {wallet} was never created"
        )));
    };
    let stored: Option<(String, i64, Vec<u8>)> = transaction
        .query_row(
            "SELECT source, revision, file FROM statement_files WHERE id = ?1 AND wallet_id = ?2",
            params![archive_id, wallet_blob],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(sql)?;
    let Some((source, target_revision, original)) = stored else {
        let root_revision = crate::read_root(transaction)?.data_revision;
        return Ok(StatementDeleteOutcome {
            changed: false,
            archive_id: archive_id.to_owned(),
            source: None,
            removed_events: 0,
            reverted_events: 0,
            root_revision,
        });
    };
    ensure_rollbackable(
        transaction,
        wallet_blob,
        archive_id,
        &source,
        target_revision,
    )?;
    let reverted_events = checked_size_u64(
        revert_heads(transaction, archive_id)?,
        "reverted statement events",
    )?;
    let removed_events = checked_size_u64(
        delete_heads(transaction, archive_id)?,
        "removed statement events",
    )?;
    delete_archive_rows(transaction, wallet_blob, archive_id)?;
    release_unused_reservation(transaction, wallet, &source, &original)?;
    if kind == "custom" && connection_archive_empty(transaction, wallet_blob)? {
        transaction
            .execute(
                "UPDATE connections SET network = NULL WHERE id = ?1 AND network IS NOT NULL",
                params![wallet_blob],
            )
            .map_err(sql)?;
    }
    let root_revision = bump_revision(transaction)?;
    let rev_sql = to_sql_u64(root_revision.0, "root data revision")?;
    transaction
        .execute(
            "UPDATE connections SET data_revision = ?2, removal_revision = ?2 WHERE id = ?1",
            params![wallet_blob, rev_sql],
        )
        .map_err(sql)?;
    Ok(StatementDeleteOutcome {
        changed: true,
        archive_id: archive_id.to_owned(),
        source: Some(source),
        removed_events,
        reverted_events,
        root_revision,
    })
}

fn ensure_rollbackable(
    connection: &Connection,
    wallet_blob: [u8; 16],
    archive_id: &str,
    source: &str,
    target_revision: i64,
) -> Result<(), StorageError> {
    if NON_ROLLBACKABLE_SOURCES.contains(&source) {
        return Err(StorageError::StatementArchiveNotRollbackable {
            archive_id: archive_id.to_owned(),
            statement_source: source.to_owned(),
        });
    }
    let newer: Option<String> = connection
        .query_row(
            "SELECT id FROM statement_files \
             WHERE wallet_id = ?1 AND revision > ?2 \
             ORDER BY revision DESC, id ASC \
             LIMIT 1",
            params![wallet_blob, target_revision],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql)?;
    if let Some(newest_archive_id) = newer {
        return Err(StorageError::StatementArchiveNotNewest {
            archive_id: archive_id.to_owned(),
            newest_archive_id,
        });
    }
    Ok(())
}

fn revert_heads(connection: &Connection, archive_id: &str) -> Result<usize, StorageError> {
    connection
        .execute(
            "UPDATE statement_heads \
             SET revision = (\
                 SELECT max(prev.revision) \
                 FROM statement_events prev \
                 WHERE prev.id = statement_heads.id AND prev.archive_id <> ?1\
             ) \
             WHERE EXISTS (\
                 SELECT 1 FROM statement_events cur \
                 WHERE cur.id = statement_heads.id \
                   AND cur.revision = statement_heads.revision \
                   AND cur.archive_id = ?1\
             ) \
               AND EXISTS (\
                 SELECT 1 FROM statement_events prev \
                 WHERE prev.id = statement_heads.id AND prev.archive_id <> ?1\
             )",
            params![archive_id],
        )
        .map_err(sql)
}

fn delete_heads(connection: &Connection, archive_id: &str) -> Result<usize, StorageError> {
    connection
        .execute(
            "DELETE FROM statement_heads \
             WHERE EXISTS (\
                 SELECT 1 FROM statement_events cur \
                 WHERE cur.id = statement_heads.id \
                   AND cur.revision = statement_heads.revision \
                   AND cur.archive_id = ?1\
             )",
            params![archive_id],
        )
        .map_err(sql)
}

fn delete_archive_rows(
    connection: &Connection,
    wallet_blob: [u8; 16],
    archive_id: &str,
) -> Result<(), StorageError> {
    connection
        .execute(
            "DELETE FROM statement_events WHERE archive_id = ?1",
            params![archive_id],
        )
        .map_err(sql)?;
    connection
        .execute(
            "DELETE FROM statement_rows WHERE file_id = ?1",
            params![archive_id],
        )
        .map_err(sql)?;
    connection
        .execute(
            "DELETE FROM statement_files WHERE id = ?1 AND wallet_id = ?2",
            params![archive_id, wallet_blob],
        )
        .map_err(sql)?;
    Ok(())
}

fn release_unused_reservation(
    connection: &Connection,
    wallet: ConnectionId,
    source: &str,
    original: &[u8],
) -> Result<(), StorageError> {
    let still_used: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM statement_files WHERE wallet_id = ?1 AND source = ?2 AND file = ?3)",
            params![connection_blob(wallet), source, original],
            |row| row.get(0),
        )
        .map_err(sql)?;
    if !still_used {
        crate::catalogue::release_statement_archive(connection, wallet, source, original)?;
    }
    Ok(())
}

fn connection_archive_empty(
    connection: &Connection,
    wallet_blob: [u8; 16],
) -> Result<bool, StorageError> {
    let has_rows: bool = connection
        .query_row(
            "SELECT EXISTS (\
                SELECT 1 FROM statement_files WHERE wallet_id = ?1 \
                UNION ALL SELECT 1 FROM ln_invoices WHERE connection_id = ?1 \
                UNION ALL SELECT 1 FROM ln_payments WHERE connection_id = ?1 \
                UNION ALL SELECT 1 FROM ln_forwards WHERE connection_id = ?1 \
                UNION ALL SELECT 1 FROM ln_channels WHERE connection_id = ?1 \
                UNION ALL SELECT 1 FROM ln_channel_moves WHERE connection_id = ?1 \
                UNION ALL SELECT 1 FROM ln_chain_moves WHERE connection_id = ?1 \
                UNION ALL SELECT 1 FROM connection_transactions WHERE connection_id = ?1 \
                UNION ALL SELECT 1 FROM watched_scripts WHERE connection_id = ?1 \
                UNION ALL SELECT 1 FROM liquid_watched_scripts WHERE connection_id = ?1\
            )",
            params![wallet_blob],
            |row| row.get(0),
        )
        .map_err(sql)?;
    Ok(!has_rows)
}
