#![doc = r" Validation that account overrides name posting lines of the current journals."]

use crate::api::StorageError;
use crate::api::event_metadata::EventMetadata;
use rusqlite::{Connection, params};

use crate::codec::map_sql_error;

#[doc = "Requires every new or changed account override to name a posting line of the current journals."]
pub(super) fn require_known_lines(
    transaction: &Connection,
    records: &[&EventMetadata],
) -> Result<(), StorageError> {
    let mut has_generation: Option<bool> = None;
    for record in records {
        let stored = crate::event_metadata::batch(
            transaction,
            std::slice::from_ref(&record.event_id),
            crate::api::PageLimit::default(),
        )?
        .pop()
        .flatten();
        for adjustment in &record.account_adjustments {
            let unchanged = stored.as_ref().is_some_and(|stored| {
                stored
                    .account_adjustments
                    .iter()
                    .any(|existing| existing == adjustment)
            });
            if unchanged {
                continue;
            }
            if has_generation.is_none() {
                has_generation = Some(
                    transaction
                        .query_row("SELECT EXISTS(SELECT 1 FROM generations)", [], |row| {
                            row.get(0)
                        })
                        .map_err(|error| map_sql_error("reading current generation", error))?,
                );
            }
            if has_generation != Some(true) {
                return Err(StorageError::InvalidInput(
                    "an account override requires a published journal generation".to_owned(),
                ));
            }
            let present: bool = transaction
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM journals j JOIN postings p ON p.journal_key=j.journal_key JOIN posting_lines l ON l.line_key=p.line_key WHERE j.journal_id=?1 AND l.line_id=?2 AND j.canonical_entity_id=?3)",
                    params![adjustment.journal_id.as_str(), adjustment.line_id.as_str(), record.event_id.as_str()],
                    |row| row.get(0),
                )
                .map_err(|error| map_sql_error("checking account override line", error))?;
            if !present {
                return Err(StorageError::InvalidInput(format!(
                    "account override names line {} that journal {} lacks in the current journals",
                    adjustment.line_id, adjustment.journal_id
                )));
            }
        }
    }
    Ok(())
}
