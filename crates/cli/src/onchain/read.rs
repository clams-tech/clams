#![doc = "Lists saved onchain sources and inspects their configuration by UUID or exact label."]

use std::num::NonZeroU32;

use clams_storage_sqlite::api::catalogue::{OnchainSourceRecord, OnchainSourceSettings};
use serde_json::{Map, Value, json};

use crate::{
    args::onchain::{GetArgs, ListArgs},
    storage::{CliResult, Output, output, record_output},
    table,
};

pub(super) fn get(args: &GetArgs) -> CliResult<Output> {
    let engine = crate::book::open()?;
    let record = super::selector::lookup(&engine.read()?, &args.source)?;
    let definition = &record.definition;
    let settings = &definition.settings;
    let cookie_path = match settings {
        OnchainSourceSettings::BitcoinRpc(settings) => Some(settings.cookie_path.as_str()),
        OnchainSourceSettings::Electrum(_) | OnchainSourceSettings::Esplora(_) => None,
    };
    let mut message = format!(
        "{} onchain source {}\nLabel: {}\nChain: {}\nURL: {}\nTimeout: {} s\nRevision: {}",
        settings.kind().as_str(),
        definition.id,
        definition.label,
        definition.chain,
        settings.target(),
        settings.timeout_seconds(),
        record.revision.0,
    );
    if let Some(path) = cookie_path {
        message.push_str("\nCookie file: ");
        message.push_str(path);
    }
    if let Some(tls) = settings.tls() {
        message.push_str("\nTLS trust: ");
        message.push_str(tls.mode());
    }
    let mut value = Map::from_iter([("schema".to_owned(), json!("clams.onchain-get.v1"))]);
    value.extend(public_record(&record));
    value.insert("url".to_owned(), json!(settings.target()));
    value.insert("cookie_path".to_owned(), json!(cookie_path));
    if let Some(tls) = settings.tls() {
        value.insert("tls_trust".to_owned(), json!(tls.mode()));
    }
    record_output(message, json!(value))
}

pub(super) fn list(args: &ListArgs) -> CliResult<Output> {
    let rows = NonZeroU32::new(args.limit).ok_or("page limit must be greater than zero")?;
    let cursor = crate::presentation::decode_optional_cursor(args.cursor.as_deref(), "onchain")?;
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let page = read.onchain_sources(
        cursor.as_ref(),
        clams_storage_sqlite::api::PageLimit::new(rows)?,
    )?;
    let next = crate::presentation::encode_optional_cursor(page.next.as_ref())?;
    let message = if page.items.is_empty() {
        "No onchain sources; add one with clams onchain add --kind KIND".to_owned()
    } else {
        let rows = page.items.iter().map(human_row).collect::<Vec<_>>();
        let mut message = table::render(&["Label", "Chain", "Kind", "Revision", "ID"], &rows);
        if let Some(cursor) = next.as_deref() {
            crate::presentation::push_continuation(&mut message, cursor);
        }
        message
    };
    let items = page.items.iter().map(public_record).collect::<Vec<_>>();
    output(
        message,
        json!({ "schema": "clams.onchain-list.v1", "items": items, "next": next }),
    )
}

fn human_row(record: &OnchainSourceRecord) -> Vec<String> {
    vec![
        record.definition.label.clone(),
        record.definition.chain.as_str().to_owned(),
        record.definition.settings.kind().as_str().to_owned(),
        record.revision.0.to_string(),
        record.definition.id.to_string(),
    ]
}

fn public_record(record: &OnchainSourceRecord) -> Map<String, Value> {
    Map::from_iter([
        ("id".to_owned(), json!(record.definition.id.to_string())),
        ("label".to_owned(), json!(record.definition.label)),
        ("chain".to_owned(), json!(record.definition.chain.as_str())),
        (
            "kind".to_owned(),
            json!(record.definition.settings.kind().as_str()),
        ),
        (
            "timeout_seconds".to_owned(),
            json!(record.definition.settings.timeout_seconds()),
        ),
        ("revision".to_owned(), json!(record.revision.0)),
    ])
}
