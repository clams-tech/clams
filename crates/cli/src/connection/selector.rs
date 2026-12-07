#![doc = "UUID and label selection (exact first, then case-insensitive) of a connection from one committed view, and a connection's label for display."]

use crate::storage::CliResult;
use clams_engine::api::PageLimit;
use clams_engine::{Engine, EngineRead};
use clams_ledger::ConnectionId;

struct ConnectionScan {
    exact: Option<ConnectionId>,
    insensitive: Option<ConnectionId>,
    labels: Vec<String>,
}

fn scan_connections(engine: &Engine, selector: &str) -> CliResult<ConnectionScan> {
    let read = engine.read()?;
    let requested_id = selector.parse::<ConnectionId>();
    let mut exact = if let Ok(id) = &requested_id {
        read.connection(*id)?.map(|record| record.id)
    } else {
        None
    };
    let mut insensitive: Option<ConnectionId> = None;
    let mut labels = Vec::new();
    let lower = selector.to_lowercase();
    let mut cursor = None;
    loop {
        let page = read.connections(cursor.as_ref(), PageLimit::default())?;
        for record in page.items {
            let Some(configuration) = read.connection_configuration(record.id)? else {
                continue;
            };
            let current_label = &configuration.configuration.label;
            labels.push(current_label.clone());
            if current_label == selector {
                record_unique(&mut exact, record.id)?;
            } else if current_label.to_lowercase() == lower {
                record_unique(&mut insensitive, record.id)?;
            }
        }
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    Ok(ConnectionScan {
        exact,
        insensitive,
        labels,
    })
}

fn record_unique(slot: &mut Option<ConnectionId>, id: ConnectionId) -> CliResult<()> {
    if let Some(previous) = *slot
        && previous != id
    {
        return Err(format!(
            "connection selector is ambiguous between {previous} and {id}; run `clams connection list` and use a UUID or exact label"
        )
        .into());
    }
    *slot = Some(id);
    Ok(())
}

#[doc = "Resolves UUID and label matches (exact first, then case-insensitive), rejecting distinct-ID ambiguity."]
pub(super) fn find_connection(engine: &Engine, selector: &str) -> CliResult<Option<ConnectionId>> {
    let scan = scan_connections(engine, selector)?;
    Ok(scan.exact.or(scan.insensitive))
}

#[doc = "Requires a UUID or label match, with actionable missing-connection suggestions."]
pub(crate) fn resolve_connection(engine: &Engine, selector: &str) -> CliResult<ConnectionId> {
    let scan = scan_connections(engine, selector)?;
    if let Some(id) = scan.exact.or(scan.insensitive) {
        return Ok(id);
    }
    if let Ok(id) = selector.parse::<ConnectionId>() {
        return Err(format!("connection {id} does not exist").into());
    }
    let lower = selector.to_lowercase();
    let mut matches: Vec<&str> = scan
        .labels
        .iter()
        .map(String::as_str)
        .filter(|name| name.to_lowercase().contains(&lower))
        .take(5)
        .collect();
    if matches.is_empty() {
        matches = scan.labels.iter().map(String::as_str).take(5).collect();
    }
    if matches.is_empty() {
        Err(format!("connection `{selector}` was not found; run `clams connection list`").into())
    } else {
        let quoted: Vec<String> = matches.into_iter().map(|l| format!("`{l}`")).collect();
        Err(format!(
            "connection `{selector}` was not found (available: {}); run `clams connection list`",
            quoted.join(", ")
        )
        .into())
    }
}

#[doc = "The saved label of connection `id`, or its UUID when it has no saved configuration."]
pub(crate) fn label(read: &EngineRead<'_>, id: ConnectionId) -> CliResult<String> {
    Ok(read
        .connection_configuration(id)?
        .map_or_else(|| id.to_string(), |record| record.configuration.label))
}
