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
        EventAnnotationEdit::AddTag(tag) => add_tag(&mut next.tags, tag.as_str()),
        EventAnnotationEdit::RemoveTag(tag) => remove_tag(&mut next.tags, tag.as_str()),
        EventAnnotationEdit::SetNote(note) => next.note = Some(note.as_str().to_owned()),
        EventAnnotationEdit::ClearNote => next.note = None,
        EventAnnotationEdit::SetExcluded(excluded) => next.excluded = *excluded,
        EventAnnotationEdit::SetBtcFiatRate(rate) => next.btc_fiat_override = Some(rate.clone()),
        EventAnnotationEdit::ClearBtcFiatRate => next.btc_fiat_override = None,
        EventAnnotationEdit::SetTaxTreatment(_)
        | EventAnnotationEdit::ClearTaxTreatment
        | EventAnnotationEdit::SetCustody(_)
        | EventAnnotationEdit::ClearCustody => apply_classification_edit(next, edit),
        EventAnnotationEdit::SetAccount { .. }
        | EventAnnotationEdit::ClearAccount { .. }
        | EventAnnotationEdit::ClearAllAccounts => apply_account_edit(next, edit),
        EventAnnotationEdit::ClearAll => clear_all(next),
    }
}

fn apply_classification_edit(next: &mut EventMetadata, edit: &EventAnnotationEdit) {
    match edit {
        EventAnnotationEdit::SetTaxTreatment(treatment) => {
            next.tax_treatment = Some(treatment.clone());
        }
        EventAnnotationEdit::ClearTaxTreatment => next.tax_treatment = None,
        EventAnnotationEdit::SetCustody(custody) => next.custody = Some(custody.clone()),
        EventAnnotationEdit::ClearCustody => next.custody = None,
        EventAnnotationEdit::AddTag(_)
        | EventAnnotationEdit::RemoveTag(_)
        | EventAnnotationEdit::SetNote(_)
        | EventAnnotationEdit::ClearNote
        | EventAnnotationEdit::SetExcluded(_)
        | EventAnnotationEdit::SetBtcFiatRate(_)
        | EventAnnotationEdit::ClearBtcFiatRate
        | EventAnnotationEdit::SetAccount { .. }
        | EventAnnotationEdit::ClearAccount { .. }
        | EventAnnotationEdit::ClearAllAccounts
        | EventAnnotationEdit::ClearAll => {}
    }
}

fn apply_account_edit(next: &mut EventMetadata, edit: &EventAnnotationEdit) {
    match edit {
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
        EventAnnotationEdit::AddTag(_)
        | EventAnnotationEdit::RemoveTag(_)
        | EventAnnotationEdit::SetNote(_)
        | EventAnnotationEdit::ClearNote
        | EventAnnotationEdit::SetExcluded(_)
        | EventAnnotationEdit::SetBtcFiatRate(_)
        | EventAnnotationEdit::ClearBtcFiatRate
        | EventAnnotationEdit::SetTaxTreatment(_)
        | EventAnnotationEdit::ClearTaxTreatment
        | EventAnnotationEdit::SetCustody(_)
        | EventAnnotationEdit::ClearCustody
        | EventAnnotationEdit::ClearAll => {}
    }
}

fn add_tag(tags: &mut Vec<String>, tag: &str) {
    if !tags.iter().any(|stored| stored == tag) {
        tags.push(tag.to_owned());
        tags.sort_unstable();
    }
}

fn remove_tag(tags: &mut Vec<String>, tag: &str) {
    if let Some(position) = tags.iter().position(|stored| stored == tag) {
        tags.remove(position);
    }
}

fn clear_all(next: &mut EventMetadata) {
    next.note = None;
    next.excluded = false;
    next.tags.clear();
    next.account_adjustments.clear();
    next.btc_fiat_override = None;
    next.tax_treatment = None;
    next.custody = None;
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
