#![doc = "Plans and applies the same validated event annotation replacement for preview and persistence."]

use super::plan::{edited, replacement_set};
use super::{
    EventAnnotationEdit, EventAnnotationError, EventAnnotationOutcome, EventAnnotationPlan,
    EventAnnotationRequest,
};
use crate::{Engine, EngineJournalRead, EngineRead};
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::event_metadata::PreparedEventMetadataChangeSet;

impl EngineRead<'_> {
    #[doc = "Validates the retained event and posting targets and returns the proposed record without writing."]
    #[doc = "# Errors"]
    #[doc = "Rejects unknown or provenance-only event targets, invalid posting/account targets and storage failures."]
    pub fn plan_event_annotation(
        &self,
        request: &EventAnnotationRequest,
    ) -> Result<EventAnnotationPlan, EventAnnotationError> {
        let current = self
            .event_annotations(std::slice::from_ref(&request.event_id))?
            .pop()
            .ok_or_else(|| {
                StorageError::Corruption("annotation read lost its requested record".into())
            })?;
        if request.edit.needs_retained_event(current.revision.0 != 0)
            && self
                .annotation_event_id(request.event_id.as_str())?
                .is_none()
        {
            return Err(EventAnnotationError::EventAbsent(request.event_id.clone()));
        }
        self.validate_account_target(request)?;
        let Some(next) = edited(&current, &request.edit) else {
            return Ok(EventAnnotationPlan {
                changed: false,
                metadata: current,
            });
        };
        let mut set = replacement_set(&current, next)?;
        set.validate()?;
        let metadata = set.records.pop().ok_or_else(|| {
            StorageError::Corruption("annotation plan lost its proposed record".into())
        })?;
        Ok(EventAnnotationPlan {
            changed: true,
            metadata,
        })
    }

    fn validate_account_target(
        &self,
        request: &EventAnnotationRequest,
    ) -> Result<(), EventAnnotationError> {
        let EventAnnotationEdit::SetAccount {
            journal_id,
            line_id,
            account_id,
            ..
        } = &request.edit
        else {
            return Ok(());
        };
        let reader = EngineJournalRead::open_raw(
            self,
            clams_storage_sqlite::api::journal::JournalReadLimits::default(),
        )?;
        let event = reader
            .get(journal_id)?
            .filter(|event| event.origin.canonical_entity_id() == request.event_id.as_str())
            .ok_or_else(|| EventAnnotationError::LineAbsent {
                journal: journal_id.clone(),
                line: line_id.clone(),
            })?;
        if !event
            .journal
            .postings()
            .iter()
            .any(|posting| posting.line_id() == line_id)
        {
            return Err(EventAnnotationError::LineAbsent {
                journal: journal_id.clone(),
                line: line_id.clone(),
            });
        }
        if self.account(*account_id)?.is_none() {
            return Err(EventAnnotationError::AccountNotLive(*account_id));
        }
        Ok(())
    }
}

impl Engine {
    #[doc = "Applies one event annotation edit using the same planning and validation as preview; an unchanged edit writes nothing."]
    #[doc = "# Errors"]
    #[doc = "Returns target validation, record-bound and persistence failures."]
    pub fn edit_event_annotation(
        &mut self,
        request: &EventAnnotationRequest,
    ) -> Result<EventAnnotationOutcome, EventAnnotationError> {
        let plan = self.read()?.plan_event_annotation(request)?;
        if !plan.changed {
            return Ok(EventAnnotationOutcome::Unchanged {
                metadata: plan.metadata,
            });
        }
        let revision = self.apply_event_metadata(&PreparedEventMetadataChangeSet {
            records: vec![plan.metadata.clone()],
        })?;
        Ok(EventAnnotationOutcome::Applied {
            revision,
            metadata: plan.metadata,
        })
    }
}
