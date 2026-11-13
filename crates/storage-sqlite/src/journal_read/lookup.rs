#![doc = r" Journal lookup by identity, by origin and in batches."]

use std::collections::BTreeMap;

use crate::api::StorageError;
use crate::api::journal::{JournalBatchItem, JournalEvent};
use clams_journal::JournalOrigin;
use clams_ledger::JournalId;
use rusqlite::params;

use super::SqliteJournalRead;
use super::candidate_decode::validate_overlay;
use super::errors::{artifact_error, limit};
use super::{Detail, checked_u64_length};
use crate::codec::map_sql_error;

impl SqliteJournalRead<'_> {
    pub(super) fn groups(
        &self,
        ids: &[JournalId],
    ) -> Result<Vec<Option<clams_ledger::JournalGroup>>, StorageError> {
        crate::journal::get_many_envelopes(&self.view.connection, ids)
            .map(|journals| {
                journals
                    .into_iter()
                    .map(|journal| journal.map(clams_journal::JournalEnvelope::into_journal))
                    .collect()
            })
            .map_err(artifact_error)
    }

    #[doc = r" Reads one journal with live metadata from the captured root view."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error if retained journal data or metadata is corrupt, violates metadata"]
    #[doc = r" contracts, or cannot be read."]
    pub fn get(&self, id: &JournalId) -> Result<Option<JournalEvent>, StorageError> {
        Ok(self
            .read_many(std::slice::from_ref(id))?
            .pop()
            .and_then(|item| item.event))
    }

    #[doc = r" Looks up every journal produced by one canonical event in stable journal-ID order."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error if the origin is invalid, results exceed the supplied bounds, or"]
    #[doc = r" retained rows cannot be decoded or read."]
    pub fn journals_by_origin(
        &self,
        origin: &JournalOrigin,
    ) -> Result<Vec<JournalEvent>, StorageError> {
        let lookup_limit = self.limits.max_journals.checked_add(1).ok_or_else(|| {
            StorageError::InvalidInput(
                "journal origin lookup limit exceeds supported range".to_owned(),
            )
        })?;
        let lookup_limit = i64::try_from(lookup_limit).map_err(|error| {
            StorageError::backend("encoding journal origin lookup limit", error)
        })?;
        let mut statement = self
            .view
            .connection
            .prepare(
                "SELECT journal_id FROM journals WHERE canonical_entity_id=?1 AND canonical_kind=?2 ORDER BY journal_id LIMIT ?3",
            )
            .map_err(|error| map_sql_error("preparing journal origin lookup", error))?;
        let ids = statement
            .query_map(
                params![
                    origin.canonical_entity_id(),
                    origin.canonical_kind(),
                    lookup_limit,
                ],
                |row| row.get::<_, String>(0),
            )
            .map_err(|error| map_sql_error("querying journal origin lookup", error))?
            .map(|row| {
                JournalId::new(
                    &row.map_err(|error| map_sql_error("reading journal origin lookup", error))?,
                )
                .map_err(|error| {
                    StorageError::Corruption(format!(
                        "invalid journal identity in origin index: {error}"
                    ))
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let id_count = checked_u64_length(ids.len(), "counting journal origin results")?;
        if id_count > self.limits.max_journals {
            return Err(limit(
                "journal origin journals",
                self.limits.max_journals,
                id_count,
            ));
        }
        self.get_many(&ids)?
            .into_iter()
            .map(|item| {
                item.event.ok_or_else(|| {
                    StorageError::Corruption(
                        "journal origin index references a missing journal".to_owned(),
                    )
                })
            })
            .collect::<Result<Vec<_>, _>>()
    }

    #[doc = r" Reads an ID batch preserving request order, duplicates, and misses."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error if the requested IDs exceed the configured journal count, metadata"]
    #[doc = r" is inconsistent, or SQLite or artifact reads fail."]
    pub fn get_many(&self, ids: &[JournalId]) -> Result<Vec<JournalBatchItem>, StorageError> {
        let id_count = checked_u64_length(ids.len(), "counting journal batch requests")?;
        if id_count > self.limits.max_journals {
            return Err(limit(
                "journal batch journals",
                self.limits.max_journals,
                id_count,
            ));
        }
        let events = self.read_many(ids)?;
        let rows = events
            .iter()
            .filter_map(|item| item.event.as_ref().map(|event| &event.journal))
            .try_fold(0_u64, |total, journal| {
                total
                    .checked_add(checked_u64_length(
                        journal.postings().len(),
                        "counting batch postings",
                    )?)
                    .ok_or_else(|| {
                        StorageError::Corruption("journal batch row count overflow".to_owned())
                    })
            })?;
        if rows > self.limits.max_rows {
            return Err(limit("journal batch rows", self.limits.max_rows, rows));
        }
        Ok(events)
    }

    fn read_many(&self, ids: &[JournalId]) -> Result<Vec<JournalBatchItem>, StorageError> {
        let details = self.details(ids)?;
        let metadata = self.metadata_many(&details)?;
        let journals = self.groups(ids)?;
        let mut linked = self.linked_accounts(ids)?;
        ids.iter()
            .cloned()
            .zip(journals)
            .zip(metadata)
            .zip(details)
            .map(|(((requested_id, journal), metadata), detail)| {
                let event = match journal {
                    None => None,
                    Some(journal) => {
                        let detail = detail.ok_or_else(|| {
                            StorageError::Corruption(
                                "journal generation lookup lost its header".to_owned(),
                            )
                        })?;
                        let event_id =
                            clams_source::EventId::new(detail.origin.canonical_entity_id())
                                .map_err(StorageError::corrupt_because(
                                    "invalid journal event ID",
                                ))?;
                        let metadata = metadata.unwrap_or_else(|| {
                            crate::api::event_metadata::EventMetadata::empty(event_id)
                        });
                        if !self.raw_source {
                            validate_overlay(&journal, &metadata)?;
                        }
                        Some(JournalEvent {
                            linked_accounts: linked.remove(journal.id()).unwrap_or_default(),
                            metadata,
                            journal,
                            kind: detail.kind,
                            origin: detail.origin,
                        })
                    }
                };
                Ok(JournalBatchItem {
                    requested_id,
                    event,
                })
            })
            .collect()
    }

    pub(super) fn details(&self, ids: &[JournalId]) -> Result<Vec<Option<Detail>>, StorageError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut unique = ids.iter().map(JournalId::as_str).collect::<Vec<_>>();
        unique.sort_unstable();
        unique.dedup();
        let placeholders = (1..=unique.len())
            .map(|index| ::std::format!("?{index}"))
            .collect::<Vec<_>>()
            .join(",");
        let sql = ::std::format!(
            "SELECT journal_id,kind,canonical_entity_id,canonical_kind FROM journals WHERE journal_id IN ({placeholders})"
        );
        let mut statement = self
            .view
            .connection
            .prepare(&sql)
            .map_err(|error| map_sql_error("preparing journal header batch", error))?;
        let rows = statement
            .query_map(rusqlite::params_from_iter(unique.iter()), |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    Detail {
                        kind: row.get(1)?,
                        origin: JournalOrigin::new(
                            row.get::<_, String>(2)?,
                            row.get::<_, String>(3)?,
                        )
                        .map_err(|error| {
                            rusqlite::Error::FromSqlConversionFailure(
                                2,
                                rusqlite::types::Type::Text,
                                Box::new(error),
                            )
                        })?,
                    },
                ))
            })
            .map_err(|error| map_sql_error("querying journal header batch", error))?;
        let mut by_id = BTreeMap::new();
        for row in rows {
            let (id, detail) =
                row.map_err(|error| map_sql_error("reading journal header batch", error))?;
            by_id.insert(id, detail);
        }
        Ok(ids
            .iter()
            .map(|id| by_id.get(id.as_str()).cloned())
            .collect())
    }

    pub(super) fn metadata_many(
        &self,
        details: &[Option<Detail>],
    ) -> Result<Vec<Option<crate::api::event_metadata::EventMetadata>>, StorageError> {
        let ids = details
            .iter()
            .map(|detail| {
                detail
                    .as_ref()
                    .map(|detail| {
                        clams_source::EventId::new(detail.origin.canonical_entity_id())
                            .map_err(StorageError::corrupt_because("invalid journal event ID"))
                    })
                    .transpose()
            })
            .collect::<Result<Vec<_>, _>>()?;
        let present = ids.iter().flatten().cloned().collect::<Vec<_>>();
        let output = crate::event_metadata::batch_records(&self.view.connection, &present)?;
        let mut output = output.into_iter();
        Ok(ids
            .into_iter()
            .map(|id| id.and_then(|_| output.next().flatten()))
            .collect())
    }
}
