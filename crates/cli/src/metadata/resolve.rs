#![doc = "Resolves an event ID, journal ID, txid or payment hash to a retained source event ID."]

use std::collections::BTreeSet;

use clams_engine::api::journal::{JournalPageQuery, JournalReadLimits};
use clams_engine::{EngineRead, JournalGenerationError, JournalReadError, ProjectionError};
use clams_ledger::JournalId;
use clams_source::EventId;

use crate::storage::CliResult;

#[doc = "Maximum journals scanned when resolving a plain 64-hex txid or payment hash."]
const HEX_RESOLVE_LIMIT: u64 = 50;

#[doc = "Resolves an exact event ID, journal ID or unique 64-hex txid/payment hash to its event ID."]
#[doc = ""]
#[doc = "Unmatched inputs fall back to `EventId::new(raw)` so orphaned or pre-process event IDs"]
#[doc = "remain editable and missing IDs still produce the command's normal not-found error."]
pub(super) fn event_id(read: &EngineRead<'_>, raw: &str) -> CliResult<EventId> {
    let candidate = EventId::new(raw)?;
    if read.event_metadata_entry(&candidate)?.is_some() {
        return Ok(candidate);
    }
    let reader = match read.journals(JournalReadLimits {
        max_journals: HEX_RESOLVE_LIMIT,
        ..JournalReadLimits::default()
    }) {
        Ok(reader) => reader,
        Err(JournalReadError::Selection(ProjectionError::Generation(
            JournalGenerationError::Missing | JournalGenerationError::Stale,
        ))) => return Ok(candidate),
        Err(error) => return Err(error.into()),
    };
    if let Ok(journal_id) = JournalId::new(raw)
        && let Some(event) = reader.get(&journal_id)?
    {
        return Ok(event.metadata.event_id);
    }
    if is_hex_hash(raw) {
        let query = JournalPageQuery {
            search: Some(raw.to_owned()),
            ..JournalPageQuery::default()
        };
        let page = reader.page(&query)?;
        let matches: BTreeSet<EventId> = page
            .items
            .into_iter()
            .map(|item| item.metadata.event_id)
            .collect();
        if matches.len() == 1
            && let Some(single) = matches.iter().next().cloned()
        {
            return Ok(single);
        }
        if matches.len() > 1 {
            let preview: Vec<&str> = matches.iter().take(5).map(EventId::as_str).collect();
            return Err(format!(
                "identifier `{raw}` matches {} events ({}); pass an exact event ID or journal ID",
                matches.len(),
                preview.join(", ")
            )
            .into());
        }
    }
    Ok(candidate)
}

fn is_hex_hash(raw: &str) -> bool {
    raw.len() == 64 && raw.bytes().all(|byte| byte.is_ascii_hexdigit())
}
