#![doc = "Plans and applies the same validated event annotation replacement for preview and persistence."]

use super::plan::{edited_many, replacement_set};
use super::{
    EventAnnotationBatchRequest, EventAnnotationEdit, EventAnnotationError, EventAnnotationOutcome,
    EventAnnotationPlan, EventAnnotationRequest,
};
use crate::{Engine, EngineJournalRead, EngineRead};
use clams_source::EventId;
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::event_metadata::PreparedEventMetadataChangeSet;

impl EngineRead<'_> {
    #[doc = "Validates one event annotation edit and returns the proposed record without writing."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects unknown or provenance-only event targets, invalid posting/account targets and storage failures."]
    pub fn plan_event_annotation(
        &self,
        request: &EventAnnotationRequest,
    ) -> Result<EventAnnotationPlan, EventAnnotationError> {
        self.plan_event_annotations(&EventAnnotationBatchRequest {
            event_id: request.event_id.clone(),
            edits: vec![request.edit.clone()],
        })
    }

    #[doc = "Plans a slice of per-event annotation batches in one read snapshot without writing."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects unknown or provenance-only event targets, invalid posting/account targets, invalid carryover dates and storage failures."]
    pub fn plan_event_annotations_batch(
        &self,
        requests: &[EventAnnotationBatchRequest],
    ) -> Result<Vec<EventAnnotationPlan>, EventAnnotationError> {
        const CHUNK: usize = 500;
        let mut plans = Vec::with_capacity(requests.len());
        for chunk in requests.chunks(CHUNK) {
            let ids: Vec<EventId> = chunk.iter().map(|req| req.event_id.clone()).collect();
            let current_records = self.event_annotations(&ids)?;
            if current_records.len() != chunk.len() {
                return Err(StorageError::Corruption(
                    "batch annotation read returned a mismatched record count".into(),
                )
                .into());
            }
            for (request, current) in chunk.iter().zip(current_records) {
                plans.push(self.plan_with_current(request, current)?);
            }
        }
        Ok(plans)
    }

    #[doc = "Validates a batch of edits on one event and returns the proposed record without writing."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects unknown or provenance-only event targets, invalid posting/account targets, invalid carryover dates and storage failures."]
    pub fn plan_event_annotations(
        &self,
        request: &EventAnnotationBatchRequest,
    ) -> Result<EventAnnotationPlan, EventAnnotationError> {
        let current = self
            .event_annotations(std::slice::from_ref(&request.event_id))?
            .pop()
            .ok_or_else(|| {
                StorageError::Corruption("annotation read lost its requested record".into())
            })?;
        self.plan_with_current(request, current)
    }

    fn plan_with_current(
        &self,
        request: &EventAnnotationBatchRequest,
        current: clams_storage_sqlite::api::event_metadata::EventMetadata,
    ) -> Result<EventAnnotationPlan, EventAnnotationError> {
        let has_stored = current.revision.0 != 0;
        let needs_retained = request
            .edits
            .iter()
            .any(|edit| edit.needs_retained_event(has_stored));
        if needs_retained
            && self
                .annotation_event_id(request.event_id.as_str())?
                .is_none()
        {
            return Err(EventAnnotationError::EventAbsent(request.event_id.clone()));
        }
        for edit in &request.edits {
            self.validate_account_target(&request.event_id, edit)?;
            self.validate_tax_treatment_target(&request.event_id, edit)?;
        }
        let Some(next) = edited_many(&current, &request.edits) else {
            return Ok(EventAnnotationPlan {
                changed: false,
                metadata: current,
            });
        };
        if let Some(custody) = &next.custody
            && request
                .edits
                .iter()
                .any(|edit| matches!(edit, EventAnnotationEdit::SetCustody(_)))
        {
            self.validate_custody_target(&request.event_id, custody, next.excluded)?;
        }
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
        event_id: &EventId,
        edit: &EventAnnotationEdit,
    ) -> Result<(), EventAnnotationError> {
        let EventAnnotationEdit::SetAccount {
            journal_id,
            line_id,
            account_id,
            ..
        } = edit
        else {
            return Ok(());
        };
        let reader = EngineJournalRead::open_raw(
            self,
            clams_storage_sqlite::api::journal::JournalReadLimits::default(),
        )?;
        let event = reader
            .get(journal_id)?
            .filter(|event| event.origin.canonical_entity_id() == event_id.as_str())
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

    #[doc = "Returns an accounting warning when remapping between owned wallet asset accounts and non-owned accounts."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns chart or storage read failures."]
    pub fn account_remap_warning(
        &self,
        source_account_id: clams_ledger::AccountId,
        target_account_id: clams_ledger::AccountId,
    ) -> Result<Option<String>, EventAnnotationError> {
        let chart = crate::chart_edit::read_chart(self)?;
        let owned = chart.owned_asset_accounts();
        let source_owned = owned.contains(&source_account_id);
        let target_owned = owned.contains(&target_account_id);
        if source_owned == target_owned {
            return Ok(None);
        }
        let source_label = self
            .account(source_account_id)?
            .map_or_else(|| source_account_id.to_string(), |a| a.definition.label);
        let target_label = self
            .account(target_account_id)?
            .map_or_else(|| target_account_id.to_string(), |a| a.definition.label);
        if target_owned {
            Ok(Some(format!(
                "remapping counterparty account `{source_label}` to owned wallet asset account `{target_label}` alters wallet asset balances without a matching wallet record; use `clams metadata custody set` for third-party custody or link an internal transfer instead"
            )))
        } else {
            Ok(Some(format!(
                "remapping owned wallet asset account `{source_label}` to non-asset account `{target_label}` removes that balance from wallet asset totals even though the wallet still holds or spent those funds; verify this is intentional"
            )))
        }
    }

    fn validate_tax_treatment_target(
        &self,
        event_id: &EventId,
        edit: &EventAnnotationEdit,
    ) -> Result<(), EventAnnotationError> {
        let EventAnnotationEdit::SetTaxTreatment(
            clams_storage_sqlite::api::event_metadata::EventTaxTreatment::CarryoverBasis {
                acquired_at,
                ..
            },
        ) = edit
        else {
            return Ok(());
        };
        if let Some(event_at) = self
            .view()
            .earliest_event_journal_timestamp(event_id.as_str())?
            && *acquired_at > event_at
        {
            return Err(EventAnnotationError::InvalidCarryoverDate {
                acquired_at: *acquired_at,
                event_at,
            });
        }
        if let Some(stmt) = self.statement_event(event_id.as_str())? {
            let stmt_at = statement_timestamp(&stmt.event.disposition)?;
            if let Some(event_at) = stmt_at
                && *acquired_at > event_at
            {
                return Err(EventAnnotationError::InvalidCarryoverDate {
                    acquired_at: *acquired_at,
                    event_at,
                });
            }
        }
        Ok(())
    }
}

fn statement_timestamp(
    disposition: &clams_journal::statement::StatementDisposition,
) -> Result<Option<clams_ledger::Timestamp>, EventAnnotationError> {
    use clams_journal::statement::StatementDisposition;
    match disposition {
        StatementDisposition::Trade(trade) => parse_statement_time(&trade.facts().settled_at),
        StatementDisposition::Movement(movement) => {
            parse_statement_time(&movement.facts().settled_at)
        }
        StatementDisposition::Endpoint(endpoint) => {
            endpoint.settled_at().map(Some).map_err(|error| {
                StorageError::Corruption(format!("invalid statement endpoint timestamp: {error}"))
                    .into()
            })
        }
        StatementDisposition::Onchain(_)
        | StatementDisposition::LiquidChain(_)
        | StatementDisposition::Review { .. }
        | StatementDisposition::Unavailable { .. } => Ok(None),
    }
}

fn parse_statement_time(
    text: &str,
) -> Result<Option<clams_ledger::Timestamp>, EventAnnotationError> {
    clams_ledger::Timestamp::parse_from_rfc3339(text)
        .map(Some)
        .map_err(|error| {
            StorageError::Corruption(format!("invalid statement timestamp: {error}")).into()
        })
}

impl Engine {
    #[doc = "Applies one event annotation edit using the same planning and validation as preview; an unchanged edit writes nothing."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns target validation, record-bound and persistence failures."]
    pub fn edit_event_annotation(
        &mut self,
        request: &EventAnnotationRequest,
    ) -> Result<EventAnnotationOutcome, EventAnnotationError> {
        self.edit_event_annotations(&EventAnnotationBatchRequest {
            event_id: request.event_id.clone(),
            edits: vec![request.edit.clone()],
        })
    }

    #[doc = "Applies one atomic batch of edits to an event's metadata; an unchanged batch writes nothing."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns target validation, record-bound and persistence failures."]
    pub fn edit_event_annotations(
        &mut self,
        request: &EventAnnotationBatchRequest,
    ) -> Result<EventAnnotationOutcome, EventAnnotationError> {
        let plan = self.read()?.plan_event_annotations(request)?;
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

    #[doc = "Applies a slice of per-event annotation batches in chunked SQLite transactions; unchanged events write nothing."]
    #[doc = ""]
    #[doc = "Returns the count of events that changed."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns target validation, record-bound and persistence failures."]
    pub fn edit_event_annotations_batch(
        &mut self,
        requests: &[EventAnnotationBatchRequest],
    ) -> Result<u64, EventAnnotationError> {
        const CHUNK: usize = 500;
        let mut changed_total = 0_u64;
        for chunk in requests.chunks(CHUNK) {
            let plans = self.read()?.plan_event_annotations_batch(chunk)?;
            let records: Vec<_> = plans
                .into_iter()
                .filter(|plan| plan.changed)
                .map(|plan| plan.metadata)
                .collect();
            if records.is_empty() {
                continue;
            }
            let changed = u64::try_from(records.len()).unwrap_or(u64::MAX);
            self.apply_event_metadata(&PreparedEventMetadataChangeSet { records })?;
            changed_total = changed_total.saturating_add(changed);
        }
        Ok(changed_total)
    }
}
