#![doc = r" Journal lookup by identity, by origin and in batches."]

use crate::api::StorageError;
use crate::api::journal::{JournalBatchItem, JournalEvent};
use clams_journal::JournalOrigin;
use clams_ledger::JournalId;
use rusqlite::params;

use super::SqliteJournalRead;
use super::errors::{artifact_error, limit};
use super::{Candidate, checked_u64_length};
use crate::codec::map_sql_error;

impl SqliteJournalRead<'_> {
    pub(super) fn candidate_groups<'a>(
        &self,
        candidates: impl Iterator<Item = &'a Candidate> + Clone,
        ids: &[JournalId],
    ) -> Result<Vec<(clams_ledger::JournalGroup, JournalOrigin)>, StorageError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let keys = candidates
            .clone()
            .map(|candidate| candidate.key)
            .collect::<Vec<_>>();
        let mut postings = crate::journal::load_postings_by_keys(&self.view.connection, &keys)
            .map_err(artifact_error)?;
        candidates
            .zip(ids.iter())
            .map(|(candidate, id)| {
                clams_journal::JournalKind::new(candidate.kind.as_str()).map_err(
                    StorageError::corrupt_because("invalid immutable journal kind"),
                )?;
                let origin = JournalOrigin::new(
                    candidate.event_id.as_str(),
                    candidate.canonical_kind.as_str(),
                )
                .map_err(StorageError::corrupt_because(
                    "invalid immutable journal origin",
                ))?;
                let timestamp =
                    clams_ledger::Timestamp::from_timestamp(candidate.seconds, candidate.nanos)
                        .ok_or_else(|| {
                            StorageError::Corruption("invalid stored journal timestamp".to_owned())
                        })?;
                let lines = postings.remove(&candidate.key).ok_or_else(|| {
                    StorageError::Corruption("selected journal disappeared".to_owned())
                })?;
                let journal = clams_ledger::JournalGroup::try_new(id.clone(), timestamp, lines)
                    .map_err(artifact_error)?;
                Ok((journal, origin))
            })
            .collect()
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
            .prepare_cached(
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
        let envelopes = crate::journal::get_many_envelopes(&self.view.connection, ids)
            .map_err(artifact_error)?;
        let event_ids = envelopes
            .iter()
            .map(|envelope| {
                envelope
                    .as_ref()
                    .map(|envelope| {
                        clams_source::EventId::new(envelope.origin().canonical_entity_id())
                            .map_err(StorageError::corrupt_because("invalid journal event ID"))
                    })
                    .transpose()
            })
            .collect::<Result<Vec<_>, _>>()?;
        let present = event_ids.iter().flatten().cloned().collect::<Vec<_>>();
        let mut metadata =
            crate::event_metadata::batch_records(&self.view.connection, &present)?.into_iter();
        let mut linked = self.linked_accounts(ids)?;
        let mut custody = self.custody_accounts(ids)?;
        ids.iter()
            .cloned()
            .zip(envelopes)
            .zip(event_ids)
            .map(|((requested_id, envelope), event_id)| {
                let event = match (envelope, event_id) {
                    (Some(envelope), Some(event_id)) => {
                        let metadata = metadata.next().flatten().unwrap_or_else(|| {
                            crate::api::event_metadata::EventMetadata::empty(event_id)
                        });
                        let kind = envelope.kind().as_str().to_owned();
                        let origin = envelope.origin().clone();
                        let journal = envelope.into_journal();
                        Some(JournalEvent {
                            linked_accounts: linked.remove(journal.id()).unwrap_or_default(),
                            custody_accounts: custody.remove(journal.id()).unwrap_or_default(),
                            metadata,
                            journal,
                            kind,
                            origin,
                        })
                    }
                    _ => None,
                };
                Ok(JournalBatchItem {
                    requested_id,
                    event,
                })
            })
            .collect()
    }
}
