#![doc = "Validates event-level third-party custody edits against the live chart and published journals."]

use clams_source::EventId;
use clams_storage_sqlite::CustodyResolutionError;
use clams_storage_sqlite::api::event_metadata::EventCustody;
use clams_storage_sqlite::api::journal::JournalReadLimits;

use super::EventAnnotationError;
use crate::EngineRead;

impl EngineRead<'_> {
    pub(super) fn validate_custody_target(
        &self,
        event_id: &EventId,
        custody: &EventCustody,
        excluded_after_edit: bool,
    ) -> Result<(), EventAnnotationError> {
        let chart = crate::chart_edit::read_chart(self)?;
        clams_storage_sqlite::validate_custody_targets(&chart, custody)
            .map_err(map_resolution_error)?;
        if excluded_after_edit {
            return Err(EventAnnotationError::UnsupportedCustodialEvent {
                event: event_id.clone(),
                reason: "event is excluded from reports; clear exclusion first".to_owned(),
            });
        }
        let Some(entry) = self.event_metadata_entry(event_id)? else {
            return Ok(());
        };
        if entry.journal_ids.is_empty() {
            return Ok(());
        }
        let reader = self.journals(JournalReadLimits::default())?;
        for journal_id in &entry.journal_ids {
            let Some(event) = reader.get(journal_id)? else {
                continue;
            };
            if !event.linked_accounts.is_empty() {
                return Err(EventAnnotationError::UnsupportedCustodialJournal {
                    journal: journal_id.clone(),
                    reason: "journal is part of an active transfer link; unlink the transfer first"
                        .to_owned(),
                });
            }
            clams_storage_sqlite::resolve_custodial_lines(&event.journal, &chart, custody)
                .map_err(map_resolution_error)?;
        }
        Ok(())
    }
}

fn map_resolution_error(error: CustodyResolutionError) -> EventAnnotationError {
    match error {
        CustodyResolutionError::AccountNotLive(account_id) => {
            EventAnnotationError::AccountNotLive(account_id)
        }
        CustodyResolutionError::InvalidAssetAccount(account_id) => {
            EventAnnotationError::InvalidCustodialAccount {
                account_id,
                expected: "a third-party custody asset account (Third-Party Custody or a subaccount)",
            }
        }
        CustodyResolutionError::InvalidLiabilityAccount(account_id) => {
            EventAnnotationError::InvalidCustodialAccount {
                account_id,
                expected: "a non-clearing liability account (such as Funds Held for Others or a subaccount)",
            }
        }
        CustodyResolutionError::UnsupportedJournal { journal_id, reason } => {
            EventAnnotationError::UnsupportedCustodialJournal {
                journal: journal_id,
                reason,
            }
        }
    }
}
