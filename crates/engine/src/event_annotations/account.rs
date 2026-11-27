#![doc = "Pure replacement and removal of sorted posting account adjustments."]

use clams_ledger::{JournalId, LineId};
use clams_storage_sqlite::api::event_metadata::EventAccountAdjustment;

pub(super) fn set(
    adjustments: &mut Vec<EventAccountAdjustment>,
    adjustment: EventAccountAdjustment,
) {
    match adjustments.binary_search_by(|stored| {
        (&stored.journal_id, &stored.line_id).cmp(&(&adjustment.journal_id, &adjustment.line_id))
    }) {
        Ok(position) => {
            if let Some(stored) = adjustments.get_mut(position)
                && stored.account_id != adjustment.account_id
            {
                *stored = adjustment;
            }
        }
        Err(position) => adjustments.insert(position, adjustment),
    }
}

pub(super) fn clear(
    adjustments: &mut Vec<EventAccountAdjustment>,
    journal_id: &JournalId,
    line_id: &LineId,
) {
    if let Ok(position) = adjustments.binary_search_by(|stored| {
        (&stored.journal_id, &stored.line_id).cmp(&(journal_id, line_id))
    }) {
        adjustments.remove(position);
    }
}
