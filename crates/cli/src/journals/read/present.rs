#![doc = "Presents journal identities, metadata and engine-adjusted account decisions."]

use std::collections::BTreeSet;

use clams_engine::adjusted_journal;
use clams_storage_sqlite::api::journal::JournalEvent;
use serde_json::{Value, json};

use crate::{
    storage::{CliResult, Output, output},
    table,
};

pub(super) fn summary_row(event: &JournalEvent) -> Vec<String> {
    vec![
        event.journal.timestamp().to_rfc3339(),
        event.kind.clone(),
        event.journal.id().to_string(),
        event.metadata.event_id.to_string(),
        connections(event).join(", "),
        [
            event.metadata.note.clone().unwrap_or_default(),
            if event.metadata.tags.is_empty() {
                String::new()
            } else {
                format!("[{}]", event.metadata.tags.join(", "))
            },
        ]
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" "),
    ]
}

pub(super) fn summary_json(event: &JournalEvent) -> serde_json::Map<String, Value> {
    serde_json::Map::from_iter([
        ("journal_id".to_owned(), json!(event.journal.id().as_str())),
        (
            "event_id".to_owned(),
            json!(event.metadata.event_id.as_str()),
        ),
        (
            "timestamp".to_owned(),
            json!(event.journal.timestamp().to_rfc3339()),
        ),
        ("kind".to_owned(), json!(event.kind)),
        ("connections".to_owned(), json!(connections(event))),
        (
            "metadata".to_owned(),
            json!(crate::event::metadata_json(&event.metadata)),
        ),
    ])
}

fn connections(event: &JournalEvent) -> Vec<String> {
    event
        .journal
        .postings()
        .iter()
        .map(clams_ledger::Posting::connection_id)
        .collect::<BTreeSet<_>>()
        .iter()
        .map(ToString::to_string)
        .collect()
}

pub(super) fn detail(event: &JournalEvent) -> CliResult<Output> {
    let effective = adjusted_journal(event)?;
    let mut rows = Vec::new();
    let mut postings = Vec::new();
    for (original, posting) in event.journal.postings().iter().zip(effective.postings()) {
        rows.push(vec![
            posting.line_id().to_string(),
            posting.account_id().to_string(),
            original.account_id().to_string(),
            posting.side().as_str().to_owned(),
            posting.amount().value().to_string(),
            posting.asset_id().to_string(),
            posting.connection_id().to_string(),
        ]);
        postings.push(json!({
            "line_id": posting.line_id().as_str(),
            "effective_account_id": posting.account_id().to_string(),
            "original_account_id": original.account_id().to_string(),
            "side": posting.side().as_str(),
            "amount": posting.amount().value().to_string(),
            "asset_id": posting.asset_id().to_string(),
            "connection_id": posting.connection_id().to_string(),
        }));
    }
    let mut value = summary_json(event);
    value.insert("postings".to_owned(), json!(postings));
    value.insert("schema".to_owned(), json!("clams.journals-get.v1"));
    output(
        format!(
            "Journal {} at {} ({})\nEvent: {}\nExcluded: {}\nNote: {}\nTags: {}\nRate override: {}\n\n{}",
            event.journal.id(),
            event.journal.timestamp().to_rfc3339(),
            event.kind,
            event.metadata.event_id,
            event.metadata.excluded,
            event.metadata.note.as_deref().unwrap_or("none"),
            event.metadata.tags.join(", "),
            event.metadata.btc_fiat_override.as_ref().map_or_else(
                || "none".to_owned(),
                |value| format!("{} {}", value.pair, value.rate),
            ),
            table::render(
                &[
                    "LINE",
                    "ACCOUNT",
                    "ORIGINAL ACCOUNT",
                    "SIDE",
                    "AMOUNT",
                    "ASSET",
                    "CONNECTION"
                ],
                &rows
            )
        ),
        Value::Object(value),
    )
}
