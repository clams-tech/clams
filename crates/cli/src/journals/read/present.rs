#![doc = "Presents journal identities, metadata and engine-adjusted account decisions."]

use std::collections::BTreeSet;

use clams_engine::{EngineRead, adjusted_journal};
use clams_ledger::{AccountId, AssetId, ConnectionId};
use clams_storage_sqlite::api::journal::JournalEvent;
use serde_json::{Value, json};

use crate::{
    connection::selector::label,
    storage::{CliResult, Output, output},
    table,
};

#[doc = "Column headings of [`summary_row`]."]
pub(super) const SUMMARY_HEADINGS: [&str; 6] = [
    "Time",
    "Kind",
    "Connections",
    "Note/tags",
    "Event",
    "Journal",
];

#[doc = "One journal under [`SUMMARY_HEADINGS`], naming its connections by label."]
pub(super) fn summary_row(read: &EngineRead<'_>, event: &JournalEvent) -> CliResult<Vec<String>> {
    let connections = connections(event)
        .into_iter()
        .map(|id| label(read, id))
        .collect::<CliResult<Vec<_>>>()?;
    Ok(vec![
        crate::display::utc(event.journal.timestamp()),
        event.kind.clone(),
        connections.join(", "),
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
        event.metadata.event_id.to_string(),
        event.journal.id().to_string(),
    ])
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
        (
            "connections".to_owned(),
            json!(
                connections(event)
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
            ),
        ),
        (
            "metadata".to_owned(),
            json!(crate::metadata::metadata_json(&event.metadata)),
        ),
    ])
}

fn connections(event: &JournalEvent) -> BTreeSet<ConnectionId> {
    event
        .journal
        .postings()
        .iter()
        .map(clams_ledger::Posting::connection_id)
        .collect()
}

#[doc = "The label of account `id`, or its UUID when the chart no longer has it."]
fn account_label(read: &EngineRead<'_>, id: AccountId) -> CliResult<String> {
    Ok(read
        .account(id)?
        .map_or_else(|| id.to_string(), |record| record.definition.label))
}

#[doc = "The code of asset `id` with its registered unit, or its UUID when the catalogue no longer has it."]
fn asset_text(read: &EngineRead<'_>, id: AssetId) -> CliResult<String> {
    Ok(read.asset(id)?.map_or_else(
        || id.to_string(),
        |record| {
            crate::display::asset_unit(&record.definition.code, record.definition.unit.as_str())
        },
    ))
}

pub(super) fn detail(read: &EngineRead<'_>, event: &JournalEvent) -> CliResult<Output> {
    let effective = adjusted_journal(event)?;
    let mut rows = Vec::new();
    let mut postings = Vec::new();
    for (original, posting) in event.journal.postings().iter().zip(effective.postings()) {
        let account = account_label(read, posting.account_id())?;
        let original_account = if original.account_id() == posting.account_id() {
            String::new()
        } else {
            account_label(read, original.account_id())?
        };
        rows.push(vec![
            account,
            original_account,
            posting.side().as_str().to_owned(),
            crate::display::amount(posting.amount()),
            asset_text(read, posting.asset_id())?,
            label(read, posting.connection_id())?,
            posting.line_id().to_string(),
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
            "{}\n\n{}",
            table::fields(&[
                vec!["Journal".to_owned(), event.journal.id().to_string()],
                vec![
                    "Time".to_owned(),
                    crate::display::utc(event.journal.timestamp())
                ],
                vec!["Kind".to_owned(), event.kind.clone()],
                vec!["Event".to_owned(), event.metadata.event_id.to_string()],
                vec!["Excluded".to_owned(), event.metadata.excluded.to_string()],
                vec![
                    "Note".to_owned(),
                    event
                        .metadata
                        .note
                        .clone()
                        .unwrap_or_else(|| "none".to_owned())
                ],
                vec![
                    "Tags".to_owned(),
                    if event.metadata.tags.is_empty() {
                        "none".to_owned()
                    } else {
                        event.metadata.tags.join(", ")
                    }
                ],
                vec![
                    "Rate override".to_owned(),
                    event.metadata.btc_fiat_override.as_ref().map_or_else(
                        || "none".to_owned(),
                        |value| format!("{} {}", value.pair, value.rate),
                    )
                ],
                vec![
                    "Tax treatment".to_owned(),
                    crate::metadata::tax_treatment_text(event.metadata.tax_treatment.as_ref()),
                ],
                vec![
                    "Custody".to_owned(),
                    crate::metadata::custody_text(read, event.metadata.custody.as_ref())?,
                ],
            ]),
            table::render(
                &[
                    "Account",
                    "Original account",
                    "Side",
                    "Amount",
                    "Asset",
                    "Connection",
                    "Line",
                ],
                &rows
            )
        ),
        Value::Object(value),
    )
}
