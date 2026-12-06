#![doc = r" Selection of whole journals bounded by the requested journal and posting row counts."]

use super::*;

impl SqliteJournalRead<'_> {
    pub(super) fn select_page(
        &self,
        query: &JournalPageQuery,
    ) -> Result<SelectedPage, StorageError> {
        query
            .validate()
            .map_err(|error| StorageError::InvalidInput(error.to_string()))?;
        let digest = query_digest(query)?;
        if let Some(cursor) = &query.after {
            self.validate_cursor(cursor, &digest)?;
        }
        let driven_tag = self.selective_tag(query)?;
        let context = SelectionContext {
            query,
            digest: &digest,
        };
        let mut scan_query = query.clone();
        let mut selected = SelectedPage {
            items: Vec::new(),
            next: query.after.clone(),
            returned_rows: 0,
        };
        loop {
            let item_count =
                checked_u64_length(selected.items.len(), "counting selected journals")?;
            let remaining_journals = self
                .limits
                .max_journals
                .checked_sub(item_count)
                .ok_or_else(|| {
                    StorageError::Corruption(
                        "journal selection exceeded its journal limit".to_owned(),
                    )
                })?;
            let chunk_size = remaining_journals;
            let CandidateBatch {
                candidates,
                metadata,
                has_more,
            } = self.candidate_batch(&scan_query, chunk_size, driven_tag)?;
            if candidates.is_empty() {
                selected.next = None;
                break;
            }
            for (candidate, metadata) in candidates.into_iter().zip(metadata) {
                if self.consider_candidate(&mut selected, candidate, metadata, &context)? {
                    return Ok(selected);
                }
            }
            if !has_more {
                selected.next = None;
                break;
            }
            let item_count =
                checked_u64_length(selected.items.len(), "counting selected journals")?;
            if item_count == self.limits.max_journals {
                break;
            }
            scan_query.after.clone_from(&selected.next);
        }
        Ok(selected)
    }

    fn candidate_batch(
        &self,
        query: &JournalPageQuery,
        chunk_size: u64,
        driven_tag: Option<&str>,
    ) -> Result<CandidateBatch, StorageError> {
        let mut candidates = self.page_candidates(
            query,
            chunk_size.checked_add(1).ok_or_else(|| {
                StorageError::InvalidInput("journal page limit exceeds supported range".to_owned())
            })?,
            driven_tag,
        )?;
        let candidate_count = checked_u64_length(candidates.len(), "counting journal candidates")?;
        let has_more = candidate_count > chunk_size;
        candidates.truncate(checked_usize(
            chunk_size,
            "converting journal candidate limit",
        )?);
        let event_ids = candidates
            .iter()
            .map(|item| item.event_id.clone())
            .collect::<Vec<_>>();
        let metadata = crate::event_metadata::batch_records(&self.view.connection, &event_ids)?;
        Ok(CandidateBatch {
            candidates,
            metadata,
            has_more,
        })
    }

    fn consider_candidate(
        &self,
        selected: &mut SelectedPage,
        candidate: Candidate,
        metadata: Option<crate::api::event_metadata::EventMetadata>,
        context: &SelectionContext<'_>,
    ) -> Result<bool, StorageError> {
        let metadata = metadata.unwrap_or_else(|| {
            crate::api::event_metadata::EventMetadata::empty(candidate.event_id.clone())
        });
        if !context.query.selects_event_with_details(
            &candidate.id,
            &candidate.kind,
            &metadata,
            &candidate.details,
        ) {
            selected.next = Some(self.cursor(&candidate, context.digest.to_owned()));
            return Ok(false);
        }
        let next_rows = selected
            .returned_rows
            .checked_add(candidate.rows)
            .ok_or_else(|| {
                StorageError::Corruption("journal posting row count overflow".to_owned())
            })?;
        if next_rows > self.limits.max_rows {
            if selected.items.is_empty() {
                return Err(limit(
                    "journal posting page",
                    self.limits.max_rows,
                    next_rows,
                ));
            }
            return Ok(true);
        }
        selected.returned_rows = next_rows;
        selected.next = Some(self.cursor(&candidate, context.digest.to_owned()));
        selected.items.push(SelectedJournal {
            candidate,
            metadata,
        });
        Ok(false)
    }
}

struct SelectionContext<'query> {
    query: &'query JournalPageQuery,
    digest: &'query str,
}

struct CandidateBatch {
    candidates: Vec<Candidate>,
    metadata: Vec<Option<crate::api::event_metadata::EventMetadata>>,
    has_more: bool,
}
