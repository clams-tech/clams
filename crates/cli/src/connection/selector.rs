#![doc = "UUID and exact-label selection of a connection from one committed view, and a connection's label for display."]

use crate::storage::CliResult;
use clams_engine::{EngineRead, LocalEngine};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::PageLimit;

#[doc = "Resolves UUID and case-sensitive label matches, rejecting distinct-ID ambiguity."]
pub(super) fn find_connection(
    engine: &LocalEngine,
    selector: &str,
) -> CliResult<Option<ConnectionId>> {
    let read = engine.read()?;
    let requested_id = selector.parse::<ConnectionId>();
    let mut found = if let Ok(id) = &requested_id {
        read.connection(*id)?.map(|record| record.id)
    } else {
        None
    };
    let mut cursor = None;
    loop {
        let page = read.connections(cursor.as_ref(), PageLimit::default())?;
        for record in page.items {
            let Some(configuration) = read.connection_configuration(record.id)? else {
                continue;
            };
            if configuration.configuration.label != selector {
                continue;
            }
            if let Some(previous) = found
                && previous != record.id
            {
                return Err(format!(
                    "connection selector is ambiguous between {previous} and {}; run connection list and use a different exact label or UUID",
                    record.id
                ).into());
            }
            found = Some(record.id);
        }
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    Ok(found)
}

#[doc = "Requires a UUID or exact label match, with actionable missing-connection errors."]
pub(crate) fn resolve_connection(engine: &LocalEngine, selector: &str) -> CliResult<ConnectionId> {
    if let Some(id) = find_connection(engine, selector)? {
        Ok(id)
    } else if let Ok(id) = selector.parse::<ConnectionId>() {
        Err(format!("connection {id} does not exist").into())
    } else {
        Err("connection label was not found; run connection list and use a UUID or case-sensitive exact label".into())
    }
}

#[doc = "The saved label of connection `id`, or its UUID when it has no saved configuration."]
pub(crate) fn label(read: &EngineRead<'_>, id: ConnectionId) -> CliResult<String> {
    Ok(read
        .connection_configuration(id)?
        .map_or_else(|| id.to_string(), |record| record.configuration.label))
}
