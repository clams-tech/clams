#![doc = "Resolves an event ID, journal ID, txid or payment hash to a retained source event or journal ID."]

use std::collections::{BTreeMap, BTreeSet};

use clams_engine::api::journal::{JournalEvent, JournalPageQuery, JournalReadLimits};
use clams_engine::{EngineRead, JournalGenerationError, JournalReadError, ProjectionError};
use clams_ledger::{ConnectionId, JournalId};
use clams_source::EventId;

use crate::storage::CliResult;

#[doc = "Maximum journals scanned when resolving a plain 64-hex txid or payment hash."]
const HEX_RESOLVE_LIMIT: u64 = 50;

#[doc = "Resolves an exact event ID, journal ID or unique 64-hex txid/payment hash to its event ID."]
pub(super) fn event_id(read: &EngineRead<'_>, raw: &str) -> CliResult<EventId> {
    event_id_with_connection(read, raw, None)
}

#[doc = "Resolves an exact event ID, journal ID or 64-hex txid/payment hash to its event ID, optionally disambiguated by `connection`."]
pub(crate) fn event_id_with_connection(
    read: &EngineRead<'_>,
    raw: &str,
    connection: Option<ConnectionId>,
) -> CliResult<EventId> {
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
            connection_id: connection,
            ..JournalPageQuery::default()
        };
        let page = reader.page(&query)?;
        let mut by_event: BTreeMap<EventId, &JournalEvent> = BTreeMap::new();
        for item in &page.items {
            by_event
                .entry(item.metadata.event_id.clone())
                .or_insert(item);
        }
        if by_event.len() == 1
            && let Some(single) = by_event.keys().next().cloned()
        {
            return Ok(single);
        }
        if by_event.len() > 1 {
            return Err(format_event_ambiguity(read, raw, &by_event)?.into());
        }
    }
    Ok(candidate)
}

#[doc = "Resolves an exact journal ID, event ID or 64-hex txid/payment hash to one journal ID, optionally disambiguated by `connection`."]
pub(crate) fn journal_id(
    read: &EngineRead<'_>,
    raw: &str,
    connection: Option<ConnectionId>,
) -> CliResult<JournalId> {
    let reader = read.journals(JournalReadLimits {
        max_journals: HEX_RESOLVE_LIMIT,
        ..JournalReadLimits::default()
    })?;
    if let Ok(direct) = JournalId::new(raw)
        && reader.get(&direct)?.is_some()
    {
        return Ok(direct);
    }
    let by_event_query = JournalPageQuery {
        event_id: Some(raw.to_owned()),
        connection_id: connection,
        ..JournalPageQuery::default()
    };
    let by_event = reader.page(&by_event_query)?;
    if let Some(found) = pick_single_journal(read, raw, &by_event.items)? {
        return Ok(found);
    }
    if is_hex_hash(raw) {
        let query = JournalPageQuery {
            search: Some(raw.to_owned()),
            connection_id: connection,
            ..JournalPageQuery::default()
        };
        let page = reader.page(&query)?;
        if let Some(found) = pick_single_journal(read, raw, &page.items)? {
            return Ok(found);
        }
    }
    Err(format!(
        "journal `{raw}` was not found; pass a journal ID, event ID, txid or payment hash from `clams journals list`"
    )
    .into())
}

fn pick_single_journal(
    read: &EngineRead<'_>,
    raw: &str,
    items: &[JournalEvent],
) -> CliResult<Option<JournalId>> {
    if items.is_empty() {
        return Ok(None);
    }
    if items.len() == 1
        && let Some(only) = items.first()
    {
        return Ok(Some(only.journal.id().clone()));
    }
    let mut lines = Vec::new();
    for item in items.iter().take(5) {
        let conns = connection_labels_of(read, item)?;
        lines.push(format!(
            "{} (kind={}, connection={}, event={})",
            item.journal.id(),
            item.kind.as_str(),
            conns,
            item.metadata.event_id
        ));
    }
    Err(format!(
        "identifier `{raw}` matches {} journals ({}); pass --connection <LABEL> or an exact journal ID",
        items.len(),
        lines.join("; ")
    )
    .into())
}

fn format_event_ambiguity(
    read: &EngineRead<'_>,
    raw: &str,
    by_event: &BTreeMap<EventId, &JournalEvent>,
) -> CliResult<String> {
    let mut lines = Vec::new();
    for (event_id, item) in by_event.iter().take(5) {
        let conns = connection_labels_of(read, item)?;
        lines.push(format!(
            "{event_id} (kind={}, connection={}, at={})",
            item.kind.as_str(),
            conns,
            crate::display::utc(item.journal.timestamp())
        ));
    }
    Ok(format!(
        "identifier `{raw}` matches {} events ({}); pass --connection <LABEL> or an exact event ID",
        by_event.len(),
        lines.join("; ")
    ))
}

fn connection_labels_of(read: &EngineRead<'_>, item: &JournalEvent) -> CliResult<String> {
    let mut ids = BTreeSet::new();
    for posting in item.journal.postings() {
        ids.insert(posting.connection_id());
    }
    let mut labels = Vec::with_capacity(ids.len());
    for id in ids {
        labels.push(crate::connection::selector::label(read, id)?);
    }
    Ok(labels.join(", "))
}

fn is_hex_hash(raw: &str) -> bool {
    raw.len() == 64 && raw.bytes().all(|byte| byte.is_ascii_hexdigit())
}
