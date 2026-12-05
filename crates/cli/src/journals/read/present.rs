#![doc = "Presents journal identities, metadata and engine-adjusted account decisions."]

use std::collections::{BTreeMap, BTreeSet};

use clams_engine::api::journal::{JournalEvent, TransferCounterpart};
use clams_engine::{EngineRead, adjusted_journal};
use clams_ledger::{AccountId, Amount, AssetId, ConnectionId};
use serde_json::{Map, Value, json};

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

#[doc = "Cached display labels for one page of journals so rendering avoids repeated SQLite reads."]
#[derive(Default)]
pub(super) struct LabelCache {
    accounts: BTreeMap<AccountId, String>,
    assets: BTreeMap<AssetId, AssetLabel>,
    connections: BTreeMap<ConnectionId, String>,
}

#[derive(Clone)]
struct AssetLabel {
    code: Option<String>,
    unit: Option<String>,
    text: String,
}

impl LabelCache {
    fn account(&mut self, read: &EngineRead<'_>, id: AccountId) -> CliResult<String> {
        if let Some(cached) = self.accounts.get(&id) {
            return Ok(cached.clone());
        }
        let resolved = read
            .account(id)?
            .map_or_else(|| id.to_string(), |record| record.definition.label);
        self.accounts.insert(id, resolved.clone());
        Ok(resolved)
    }

    fn asset(&mut self, read: &EngineRead<'_>, id: AssetId) -> CliResult<AssetLabel> {
        if let Some(cached) = self.assets.get(&id) {
            return Ok(cached.clone());
        }
        let resolved = read.asset(id)?.map_or_else(
            || AssetLabel {
                code: None,
                unit: None,
                text: id.to_string(),
            },
            |record| {
                let text = crate::display::asset_unit(
                    &record.definition.code,
                    record.definition.unit.as_str(),
                );
                AssetLabel {
                    code: Some(record.definition.code),
                    unit: Some(record.definition.unit.as_str().to_owned()),
                    text,
                }
            },
        );
        self.assets.insert(id, resolved.clone());
        Ok(resolved)
    }

    fn connection(&mut self, read: &EngineRead<'_>, id: ConnectionId) -> CliResult<String> {
        if let Some(cached) = self.connections.get(&id) {
            return Ok(cached.clone());
        }
        let resolved = label(read, id)?;
        self.connections.insert(id, resolved.clone());
        Ok(resolved)
    }
}

#[doc = "One journal under [`SUMMARY_HEADINGS`], naming its connections by label."]
pub(super) fn summary_row(
    read: &EngineRead<'_>,
    cache: &mut LabelCache,
    event: &JournalEvent,
) -> CliResult<Vec<String>> {
    let connections = connections(event)
        .into_iter()
        .map(|id| cache.connection(read, id))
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

#[doc = "One journal list entry with resolved connection labels and effective postings."]
pub(super) fn summary_json(
    read: &EngineRead<'_>,
    cache: &mut LabelCache,
    event: &JournalEvent,
) -> CliResult<Value> {
    let mut map = base_json(read, cache, event)?;
    let effective = adjusted_journal(event)?;
    let mut postings = Vec::with_capacity(effective.postings().len());
    for posting in effective.postings() {
        let asset = cache.asset(read, posting.asset_id())?;
        postings.push(json!({
            "line_id": posting.line_id().as_str(),
            "account_id": posting.account_id().to_string(),
            "account_label": cache.account(read, posting.account_id())?,
            "side": posting.side().as_str(),
            "amount": amount_json(posting.amount()),
            "asset_id": posting.asset_id().to_string(),
            "asset_code": asset.code,
            "unit": asset.unit,
            "connection_id": posting.connection_id().to_string(),
            "connection_label": cache.connection(read, posting.connection_id())?,
        }));
    }
    map.insert("postings".to_owned(), json!(postings));
    Ok(Value::Object(map))
}

fn base_json(
    read: &EngineRead<'_>,
    cache: &mut LabelCache,
    event: &JournalEvent,
) -> CliResult<Map<String, Value>> {
    let ids = connections(event);
    let mut labels = Map::with_capacity(ids.len());
    for id in &ids {
        labels.insert(id.to_string(), json!(cache.connection(read, *id)?));
    }
    Ok(Map::from_iter([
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
            json!(ids.iter().map(ToString::to_string).collect::<Vec<_>>()),
        ),
        ("connection_labels".to_owned(), Value::Object(labels)),
        (
            "metadata".to_owned(),
            json!(crate::metadata::metadata_json(&event.metadata)),
        ),
    ]))
}

fn amount_json(amount: Amount) -> Value {
    json!({"value": amount.to_string(), "precision": amount.precision()})
}

fn connections(event: &JournalEvent) -> BTreeSet<ConnectionId> {
    event
        .journal
        .postings()
        .iter()
        .map(clams_ledger::Posting::connection_id)
        .collect()
}

pub(super) fn detail(
    read: &EngineRead<'_>,
    event: &JournalEvent,
    counterparts: &[TransferCounterpart],
) -> CliResult<Output> {
    let mut cache = LabelCache::default();
    let effective = adjusted_journal(event)?;
    let mut rows = Vec::new();
    let mut postings = Vec::new();
    for (original, posting) in event.journal.postings().iter().zip(effective.postings()) {
        let account = cache.account(read, posting.account_id())?;
        let original_account_label = cache.account(read, original.account_id())?;
        let original_account_cell = if original.account_id() == posting.account_id() {
            String::new()
        } else {
            original_account_label.clone()
        };
        let asset = cache.asset(read, posting.asset_id())?;
        let connection_label = cache.connection(read, posting.connection_id())?;
        rows.push(vec![
            account.clone(),
            original_account_cell,
            posting.side().as_str().to_owned(),
            crate::display::amount(posting.amount()),
            asset.text,
            connection_label.clone(),
            posting.line_id().to_string(),
        ]);
        postings.push(json!({
            "line_id": posting.line_id().as_str(),
            "effective_account_id": posting.account_id().to_string(),
            "effective_account_label": account,
            "original_account_id": original.account_id().to_string(),
            "original_account_label": original_account_label,
            "side": posting.side().as_str(),
            "amount": amount_json(posting.amount()),
            "asset_id": posting.asset_id().to_string(),
            "asset_code": asset.code,
            "unit": asset.unit,
            "connection_id": posting.connection_id().to_string(),
            "connection_label": connection_label,
        }));
    }
    let (counterpart_json, counterpart_text) = render_counterparts(read, &mut cache, counterparts)?;
    let mut value = base_json(read, &mut cache, event)?;
    value.insert("postings".to_owned(), json!(postings));
    value.insert("transfer_counterparts".to_owned(), json!(counterpart_json));
    value.insert("schema".to_owned(), json!("clams.journals-get.v1"));
    let mut fields = detail_fields(read, event)?;
    if !counterpart_text.is_empty() {
        fields.push(vec![
            "Transfer counterparts".to_owned(),
            counterpart_text.join("; "),
        ]);
    }
    output(
        format!(
            "{}\n\n{}",
            table::fields(&fields),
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

fn render_counterparts(
    read: &EngineRead<'_>,
    cache: &mut LabelCache,
    counterparts: &[TransferCounterpart],
) -> CliResult<(Vec<Value>, Vec<String>)> {
    let mut json_rows = Vec::with_capacity(counterparts.len());
    let mut text_rows = Vec::with_capacity(counterparts.len());
    for item in counterparts {
        let conn_label = cache.connection(read, item.connection_id)?;
        text_rows.push(format!(
            "{conn_label} ({}): {}",
            item.mechanism.as_str(),
            item.journal_id
        ));
        json_rows.push(json!({
            "journal_id": item.journal_id.as_str(),
            "connection_id": item.connection_id.to_string(),
            "connection_label": conn_label,
            "mechanism": item.mechanism.as_str(),
        }));
    }
    Ok((json_rows, text_rows))
}

fn detail_fields(read: &EngineRead<'_>, event: &JournalEvent) -> CliResult<Vec<Vec<String>>> {
    Ok(vec![
        vec!["Journal".to_owned(), event.journal.id().to_string()],
        vec![
            "Time".to_owned(),
            crate::display::utc(event.journal.timestamp()),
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
                .unwrap_or_else(|| "none".to_owned()),
        ],
        vec![
            "Tags".to_owned(),
            if event.metadata.tags.is_empty() {
                "none".to_owned()
            } else {
                event.metadata.tags.join(", ")
            },
        ],
        vec![
            "Rate override".to_owned(),
            event.metadata.btc_fiat_override.as_ref().map_or_else(
                || "none".to_owned(),
                |value| format!("{} {}", value.pair, value.rate),
            ),
        ],
        vec![
            "Tax treatment".to_owned(),
            crate::metadata::tax_treatment_text(event.metadata.tax_treatment.as_ref()),
        ],
        vec![
            "Custody".to_owned(),
            crate::metadata::custody_text(read, event.metadata.custody.as_ref())?,
        ],
    ])
}
