#![doc = "Single-journal lookup of paired transfer counterparts across user links, Lightning hashes and settlement link keys."]

use std::collections::BTreeSet;

use clams_chart::{AssetAccount, StandardAccount};
use clams_journal::decisions::TransferLinkStatus;
use clams_ledger::{AccountId, JournalId};
use rusqlite::{OptionalExtension as _, params_from_iter, types::Value};

use super::SqliteJournalRead;
use crate::UNIT_KIND_LIGHTNING_HASH;
use crate::api::StorageError;
use crate::api::journal::{StoredTransferMechanism, TransferCounterpart};
use crate::codec::{account_blob, decode_connection, map_sql_error};

impl SqliteJournalRead<'_> {
    #[doc = "Returns deduplicated transfer counterparts paired with `id` via user links, Lightning hash or settlement link key."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns SQLite read or stored-row decoding errors."]
    pub fn transfer_counterparts(
        &self,
        id: &JournalId,
    ) -> Result<Vec<TransferCounterpart>, StorageError> {
        let mut results = BTreeSet::<TransferCounterpart>::new();
        let links = self.view.transfer_links()?;
        collect_user_link_counterparts(id, links, &mut results);
        let clearing_id = StandardAccount::Asset(AssetAccount::InternalTransferClearing).id();
        let adjustments =
            crate::read::transfer_links::adjustments_cte(links, self.view.custody_overlays()?);
        if let Some(meta) = self.journal_clearing_meta(id, &adjustments, clearing_id)? {
            if meta.unit_kind == UNIT_KIND_LIGHTNING_HASH {
                self.collect_unit_counterparts(&meta, &adjustments, clearing_id, &mut results)?;
            }
            if let Some(link_key) = meta.link_key.as_deref() {
                self.collect_linked_counterparts(
                    &meta,
                    link_key,
                    &adjustments,
                    clearing_id,
                    &mut results,
                )?;
            }
        }
        Ok(results.into_iter().collect())
    }

    fn journal_clearing_meta(
        &self,
        id: &JournalId,
        adjustments: &str,
        clearing_id: AccountId,
    ) -> Result<Option<JournalClearingMeta>, StorageError> {
        let sql = format!(
            "WITH RECURSIVE {adjustments}
             SELECT j.journal_key, j.unit_kind, j.unit_key, j.link_key, p.side
             FROM journals j
             JOIN postings p ON p.journal_key = j.journal_key
             JOIN posting_lines l ON l.line_key = p.line_key
             LEFT JOIN effective_adjustments a
               ON a.journal_id = j.journal_id AND a.event_id = j.canonical_entity_id
              AND a.line_id = l.line_id
             WHERE j.journal_id = ?1
               AND COALESCE(a.account_id, p.account_id) = ?2
               AND NOT EXISTS (
                   SELECT 1 FROM main.event_metadata m
                   WHERE m.event_id = j.canonical_entity_id AND m.excluded = 1
               )
             LIMIT 1"
        );
        let operation = "reading journal clearing metadata";
        let row = self
            .view
            .connection
            .query_row(
                &sql,
                rusqlite::params![id.as_str(), account_blob(clearing_id).as_slice()],
                |row| {
                    Ok(JournalClearingMeta {
                        journal_key: row.get(0)?,
                        unit_kind: row.get(1)?,
                        unit_key: row.get(2)?,
                        link_key: row.get(3)?,
                        side: row.get(4)?,
                    })
                },
            )
            .optional()
            .map_err(|error| map_sql_error(operation, error))?;
        Ok(row)
    }

    fn collect_unit_counterparts(
        &self,
        meta: &JournalClearingMeta,
        adjustments: &str,
        clearing_id: AccountId,
        results: &mut BTreeSet<TransferCounterpart>,
    ) -> Result<(), StorageError> {
        let sql = counterparts_sql(
            adjustments,
            "j.unit_kind = ?1 AND j.unit_key = ?2 AND j.journal_key <> ?3",
            4,
            5,
        );
        self.run_counterpart_query(
            &sql,
            &[
                Value::Integer(meta.unit_kind),
                Value::Blob(meta.unit_key.clone()),
                Value::Integer(meta.journal_key),
                Value::Blob(account_blob(clearing_id).to_vec()),
                Value::Integer(meta.side),
            ],
            StoredTransferMechanism::Lightning,
            results,
        )
    }

    fn collect_linked_counterparts(
        &self,
        meta: &JournalClearingMeta,
        link_key: &[u8],
        adjustments: &str,
        clearing_id: AccountId,
        results: &mut BTreeSet<TransferCounterpart>,
    ) -> Result<(), StorageError> {
        let sql = counterparts_sql(adjustments, "j.link_key = ?1 AND j.journal_key <> ?2", 3, 4);
        self.run_counterpart_query(
            &sql,
            &[
                Value::Blob(link_key.to_vec()),
                Value::Integer(meta.journal_key),
                Value::Blob(account_blob(clearing_id).to_vec()),
                Value::Integer(meta.side),
            ],
            StoredTransferMechanism::Linked,
            results,
        )
    }

    fn run_counterpart_query(
        &self,
        sql: &str,
        params: &[Value],
        mechanism: StoredTransferMechanism,
        results: &mut BTreeSet<TransferCounterpart>,
    ) -> Result<(), StorageError> {
        let operation = "loading transfer counterparts";
        let mut stmt = self
            .view
            .connection
            .prepare(sql)
            .map_err(|error| map_sql_error(operation, error))?;
        let mut rows = stmt
            .query(params_from_iter(params.iter()))
            .map_err(|error| map_sql_error(operation, error))?;
        while let Some(row) = rows
            .next()
            .map_err(|error| map_sql_error(operation, error))?
        {
            let jid_text: String = row
                .get(0)
                .map_err(|error| map_sql_error(operation, error))?;
            let conn_bytes: Vec<u8> = row
                .get(1)
                .map_err(|error| map_sql_error(operation, error))?;
            let journal_id = JournalId::new(&jid_text).map_err(|error| {
                StorageError::Corruption(format!("invalid journal id: {error}"))
            })?;
            results.insert(TransferCounterpart {
                journal_id,
                connection_id: decode_connection(&conn_bytes)?,
                mechanism,
            });
        }
        Ok(())
    }
}

struct JournalClearingMeta {
    journal_key: i64,
    unit_kind: i64,
    unit_key: Vec<u8>,
    link_key: Option<Vec<u8>>,
    side: i64,
}

fn counterparts_sql(
    adjustments: &str,
    match_clause: &str,
    clearing_param: usize,
    side_param: usize,
) -> String {
    format!(
        "WITH RECURSIVE {adjustments}
         SELECT DISTINCT j.journal_id, i.connection_id
         FROM journals j
         JOIN postings p ON p.journal_key = j.journal_key
         JOIN posting_lines l ON l.line_key = p.line_key
         JOIN instruments i ON i.instrument_key = p.instrument_key
         LEFT JOIN effective_adjustments a
           ON a.journal_id = j.journal_id AND a.event_id = j.canonical_entity_id
          AND a.line_id = l.line_id
         WHERE {match_clause}
           AND COALESCE(a.account_id, p.account_id) = ?{clearing_param}
           AND p.side <> ?{side_param}
           AND NOT EXISTS (
               SELECT 1 FROM main.event_metadata m
               WHERE m.event_id = j.canonical_entity_id AND m.excluded = 1
           )"
    )
}

fn collect_user_link_counterparts(
    id: &JournalId,
    links: &[crate::api::transfer_links::ResolvedTransferLink],
    results: &mut BTreeSet<TransferCounterpart>,
) {
    for resolved in links {
        if !matches!(resolved.status, TransferLinkStatus::Active(_)) {
            continue;
        }
        if resolved.link.from.journal_id == *id
            && let Some(Some(facts)) = resolved.endpoints.get(1)
            && let Some(&(connection_id, _)) = facts.custodies.first()
        {
            results.insert(TransferCounterpart {
                journal_id: resolved.link.to.journal_id.clone(),
                connection_id,
                mechanism: StoredTransferMechanism::UserLink,
            });
        } else if resolved.link.to.journal_id == *id
            && let Some(Some(facts)) = resolved.endpoints.first()
            && let Some(&(connection_id, _)) = facts.custodies.first()
        {
            results.insert(TransferCounterpart {
                journal_id: resolved.link.from.journal_id.clone(),
                connection_id,
                mechanism: StoredTransferMechanism::UserLink,
            });
        }
    }
}
