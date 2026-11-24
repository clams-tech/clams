#![doc = "Pure planning of journal annotation replacements and record revisions."]

use clams_ledger::Revision;
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::event_metadata::{
    EventAccountAdjustment, EventMetadata, PreparedEventMetadataChangeSet,
};

use super::EventAnnotationEdit;

#[doc = r" Applies one edit to a copy of `current`, or returns `None` when it already holds."]
pub(super) fn edited(current: &EventMetadata, edit: &EventAnnotationEdit) -> Option<EventMetadata> {
    let mut next = current.clone();
    match edit {
        EventAnnotationEdit::AddTag(tag) => {
            if current.tags.iter().any(|stored| stored == tag.as_str()) {
                return None;
            }
            next.tags.push(tag.to_string());
            next.tags.sort_unstable();
        }
        EventAnnotationEdit::RemoveTag(tag) => {
            let position = current
                .tags
                .iter()
                .position(|stored| stored == tag.as_str())?;
            next.tags.remove(position);
        }
        EventAnnotationEdit::SetNote(note) => {
            next.note = Some(note.as_str().to_owned());
        }
        EventAnnotationEdit::ClearNote => {
            next.note = None;
        }
        EventAnnotationEdit::SetExcluded(excluded) => next.excluded = *excluded,
        EventAnnotationEdit::SetBtcFiatRate(rate) => next.btc_fiat_override = Some(rate.clone()),
        EventAnnotationEdit::ClearBtcFiatRate => next.btc_fiat_override = None,
        EventAnnotationEdit::SetTaxTreatment(treatment) => {
            next.tax_treatment = Some(treatment.clone());
        }
        EventAnnotationEdit::ClearTaxTreatment => next.tax_treatment = None,
        EventAnnotationEdit::SetAccount {
            journal_id,
            line_id,
            account_id,
            changed_at,
        } => {
            let adjustment = EventAccountAdjustment {
                journal_id: journal_id.clone(),
                line_id: line_id.clone(),
                account_id: *account_id,
                changed_at: *changed_at,
            };
            super::account::set(&mut next.account_adjustments, adjustment)?;
        }
        EventAnnotationEdit::ClearAccount {
            journal_id,
            line_id,
        } => {
            super::account::clear(&mut next.account_adjustments, journal_id, line_id)?;
        }
    }
    (next != *current).then_some(next)
}

pub(super) fn replacement_set(
    current: &EventMetadata,
    mut record: EventMetadata,
) -> Result<PreparedEventMetadataChangeSet, StorageError> {
    record.revision =
        Revision(current.revision.0.checked_add(1).ok_or_else(|| {
            StorageError::InvalidInput("event metadata revision overflow".into())
        })?);
    Ok(PreparedEventMetadataChangeSet {
        records: vec![record],
    })
}
