#![doc = "Presents journal identities, metadata and engine-adjusted account decisions."]

use std::collections::BTreeSet;

use clams_engine::api::journal::{JournalEvent, TransferCounterpart};
use clams_engine::{EngineRead, adjusted_journal};
use clams_ledger::{Amount, ConnectionId};
use clams_rates::FiatCode;
use serde_json::{Map, Value, json};

use super::cache::LabelCache;
use crate::{
    report::fiat::FiatPricer,
    storage::{CliResult, Output, output},
    table,
};

#[doc = "Column headings of human `journals list` output."]
pub(super) const HUMAN_SUMMARY_HEADINGS: [&str; 6] = [
    "Time",
    "Kind",
    "Amount",
    "Connections",
    "Note/tags",
    "Journal",
];

#[doc = "Column headings of `--plain` `journals list` output."]
pub(super) const PLAIN_SUMMARY_HEADINGS: [&str; 7] = [
    "Time",
    "Kind",
    "Amount",
    "Connections",
    "Note/tags",
    "Event",
    "Journal",
];

#[doc = "One journal under human or plain summary headings, naming its connections and signed net amount."]
pub(super) fn summary_row(
    read: &EngineRead<'_>,
    cache: &mut LabelCache,
    pricer: &mut FiatPricer,
    event: &JournalEvent,
    fiats: &[FiatCode],
    include_event: bool,
) -> CliResult<Vec<String>> {
    let connections = connections(event)
        .into_iter()
        .map(|id| cache.connection(read, id))
        .collect::<CliResult<Vec<_>>>()?;
    let net = super::net::journal_net_amounts(read, cache, event)?;
    let amount_cell = super::net::display_cell(&net);
    let note_tags = super::cache::summary_note_cell(event);
    let mut row = vec![
        crate::display::utc(event.journal.timestamp()),
        event.kind.clone(),
        amount_cell,
    ];
    if !fiats.is_empty() {
        row.push(fiat_cell(read, pricer, event, &net, fiats)?);
    }
    row.push(connections.join(", "));
    row.push(note_tags);
    if include_event {
        row.push(event.metadata.event_id.to_string());
    }
    row.push(event.journal.id().to_string());
    Ok(row)
}

#[doc = "One journal list entry with resolved connection labels, signed net amounts and optional effective postings."]
pub(super) fn summary_json(
    read: &EngineRead<'_>,
    cache: &mut LabelCache,
    pricer: &mut FiatPricer,
    event: &JournalEvent,
    fiats: &[FiatCode],
    compact: bool,
) -> CliResult<Value> {
    let mut map = base_json(read, cache, event)?;
    let effective = adjusted_journal(event)?;
    let net = super::net::net_amounts_from_group(read, cache, &effective)?;
    map.insert("net_amounts".to_owned(), json!(super::net::to_json(&net)));
    if !fiats.is_empty() {
        let items: Vec<_> = net
            .iter()
            .map(|n| (n.asset_code.as_deref(), n.signed_decimal))
            .collect();
        let valued = pricer.value_items(
            read,
            fiats,
            event.journal.timestamp(),
            &items,
            event.metadata.btc_fiat_override.as_ref(),
        )?;
        map.insert("fiat_valuations".to_owned(), Value::Object(valued));
    }
    if compact {
        let mut accounts = std::collections::BTreeSet::new();
        for posting in effective.postings() {
            accounts.insert(cache.account(read, posting.account_id())?.label);
        }
        map.insert(
            "accounts".to_owned(),
            json!(accounts.into_iter().collect::<Vec<_>>()),
        );
    } else {
        let mut postings = Vec::with_capacity(effective.postings().len());
        for posting in effective.postings() {
            let account = cache.account(read, posting.account_id())?;
            let asset = cache.asset(read, posting.asset_id())?;
            postings.push(json!({
                "line_id": posting.line_id().as_str(),
                "account_id": posting.account_id().to_string(),
                "account_label": account.label,
                "account_key": account.key,
                "account_kind": account.kind,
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
    }
    Ok(Value::Object(map))
}

fn fiat_cell(
    read: &EngineRead<'_>,
    pricer: &mut FiatPricer,
    event: &JournalEvent,
    net: &[super::net::NetAmount],
    fiats: &[FiatCode],
) -> CliResult<String> {
    let items: Vec<_> = net
        .iter()
        .map(|n| (n.asset_code.as_deref(), n.signed_decimal))
        .collect();
    let valued = pricer.value_items(
        read,
        fiats,
        event.journal.timestamp(),
        &items,
        event.metadata.btc_fiat_override.as_ref(),
    )?;
    let mut parts = Vec::with_capacity(fiats.len());
    for fiat in fiats {
        let code = fiat.as_str();
        let text = valued
            .get(code)
            .and_then(|val| val.get("value").and_then(Value::as_str))
            .map_or_else(
                || format!("unpriced {code}"),
                |raw| format!("{} {code}", crate::display::decimal_text(raw)),
            );
        parts.push(text);
    }
    Ok(parts.join(", "))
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
        ("memo".to_owned(), json!(event.details.memo)),
        ("label".to_owned(), json!(event.details.label)),
        ("payment_hash".to_owned(), json!(event.details.payment_hash)),
        (
            "counterparty_address".to_owned(),
            json!(event.details.counterparty_address),
        ),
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
    fiats: &[FiatCode],
) -> CliResult<Output> {
    let mut cache = LabelCache::new(read)?;
    let mut pricer = FiatPricer::default();
    let effective = adjusted_journal(event)?;
    let net = super::net::net_amounts_from_group(read, &mut cache, &effective)?;
    let mut rows = Vec::new();
    let mut postings = Vec::new();
    for (original, posting) in event.journal.postings().iter().zip(effective.postings()) {
        let account = cache.account(read, posting.account_id())?;
        let original_account = cache.account(read, original.account_id())?;
        let original_account_cell = if original.account_id() == posting.account_id() {
            String::new()
        } else {
            original_account.label.clone()
        };
        let asset = cache.asset(read, posting.asset_id())?;
        let connection_label = cache.connection(read, posting.connection_id())?;
        rows.push(vec![
            account.label.clone(),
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
            "effective_account_label": account.label,
            "effective_account_key": account.key,
            "effective_account_kind": account.kind,
            "original_account_id": original.account_id().to_string(),
            "original_account_label": original_account.label,
            "original_account_key": original_account.key,
            "original_account_kind": original_account.kind,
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
    value.insert("net_amounts".to_owned(), json!(super::net::to_json(&net)));
    let mut fields = super::cache::detail_fields(read, event)?;
    if !fiats.is_empty() {
        let items: Vec<_> = net
            .iter()
            .map(|n| (n.asset_code.as_deref(), n.signed_decimal))
            .collect();
        let valued = pricer.value_items(
            read,
            fiats,
            event.journal.timestamp(),
            &items,
            event.metadata.btc_fiat_override.as_ref(),
        )?;
        value.insert("fiat_valuations".to_owned(), Value::Object(valued));
        fields.push(vec![
            "Fiat value".to_owned(),
            fiat_cell(read, &mut pricer, event, &net, fiats)?,
        ]);
    }
    value.insert("postings".to_owned(), json!(postings));
    value.insert("transfer_counterparts".to_owned(), json!(counterpart_json));
    value.insert("schema".to_owned(), json!("clams.journals-get.v1"));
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
