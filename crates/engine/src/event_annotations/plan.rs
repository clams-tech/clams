#![doc = "Pure planning of journal annotation replacements and record revisions."]

use clams_ledger::Revision;
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::event_metadata::{
    EventAccountAdjustment, EventMetadata, PreparedEventMetadataChangeSet,
};

use super::EventAnnotationEdit;

#[doc = r" Applies one or more edits sequentially to a copy of `current`, or returns `None` when nothing changed."]
pub(super) fn edited_many(
    current: &EventMetadata,
    edits: &[EventAnnotationEdit],
) -> Option<EventMetadata> {
    let mut next = current.clone();
    for edit in edits {
        apply_one(&mut next, edit);
    }
    (next != *current).then_some(next)
}

fn apply_one(next: &mut EventMetadata, edit: &EventAnnotationEdit) {
    match edit {
        EventAnnotationEdit::AddTag(tag) => {
            if !next.tags.iter().any(|stored| stored == tag.as_str()) {
                next.tags.push(tag.to_string());
                next.tags.sort_unstable();
            }
        }
        EventAnnotationEdit::RemoveTag(tag) => {
            if let Some(position) = next.tags.iter().position(|stored| stored == tag.as_str()) {
                next.tags.remove(position);
            }
        }
        EventAnnotationEdit::SetNote(note) => next.note = Some(note.as_str().to_owned()),
        EventAnnotationEdit::ClearNote => next.note = None,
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
            super::account::set(&mut next.account_adjustments, adjustment);
        }
        EventAnnotationEdit::ClearAccount {
            journal_id,
            line_id,
        } => {
            super::account::clear(&mut next.account_adjustments, journal_id, line_id);
        }
        EventAnnotationEdit::ClearAllAccounts => next.account_adjustments.clear(),
        EventAnnotationEdit::ClearAll => {
            next.note = None;
            next.excluded = false;
            next.tags.clear();
            next.account_adjustments.clear();
            next.btc_fiat_override = None;
            next.tax_treatment = None;
        }
    }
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
