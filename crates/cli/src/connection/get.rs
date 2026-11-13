#![doc = "Offline connection summaries with shared identity presentation and safe stored status."]

mod summary;

use clams_engine::{LocalEngine, LocalEngineFactory};
use clams_storage_sqlite::api::ConnectionState;
use serde_json::{Value, json};

use super::{display, selector};
use crate::{
    args::connection::get::GetArgs,
    storage::{CliResult, Output, output},
    table,
};

pub(super) fn run(args: &GetArgs) -> CliResult<Output> {
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let id = selector::resolve_connection(&engine, &args.connection)?;
    let read = engine.read()?;
    let descriptor = read
        .connection_descriptor(id)?
        .ok_or("selected connection is unavailable")?;
    let configuration = descriptor.configuration.as_ref();
    let settings = configuration.and_then(|record| record.configuration.settings.as_ref());
    let active = descriptor.connection.state == ConnectionState::Active;
    let last_sync = if let Some(record) = configuration.filter(|_| active) {
        display::last_sync(&read, id, record)?
    } else {
        read.connection_last_sync(id)?
    };
    let sync_status = match settings.filter(|_| active) {
        Some(settings) => summary::sync_status(&read, id, settings)?,
        None => Value::Null,
    };
    let archive = summary::archive(&engine, id, descriptor.connection.kind)?;
    let network = settings
        .map(|settings| summary::network(&read, id, settings))
        .transpose()?
        .unwrap_or(Value::Null);
    let value = json!({
        "schema": "clams.connection-get.v1",
        "connection_id": id.to_string(),
        "kind": descriptor.connection.kind,
        "state": descriptor.connection.state,
        "label": configuration.map(|record| &record.configuration.label),
        "configured": settings.is_some(),
        "network": network,
        "binding": {
            "connection_generation": descriptor.connection.generation,
            "configuration_revision": configuration.map(|record| record.revision),
            "data_revision": read.connection_data_revision(id)?,
        },
        "last_sync": last_sync,
        "sync_status": sync_status,
        "archive": archive,
    });
    let bytes = u64::try_from(serde_json::to_vec(&value)?.len())?;
    if bytes > args.max_bytes {
        return Err(format!("inspection summary requires {bytes} JSON bytes, exceeding --max-bytes {}; increase --max-bytes", args.max_bytes).into());
    }
    let identity = display::human_row(&descriptor, last_sync);
    let mut rows = ["ID", "Kind", "State", "Label", "Last Sync"]
        .into_iter()
        .zip(identity)
        .map(|(name, value)| vec![name.to_owned(), value])
        .collect::<Vec<_>>();
    rows.push(vec![
        "Configured for sync".into(),
        settings.is_some().to_string(),
    ]);
    rows.push(vec!["Network".into(), present(&network)]);
    append_summary(&mut rows, "Sync", &sync_status);
    append_summary(&mut rows, "Archive", &archive);
    output(table::render(&["FIELD", "VALUE"], &rows), value)
}

fn append_summary(rows: &mut Vec<Vec<String>>, label: &str, value: &Value) {
    if let Some(fields) = value.as_object() {
        for (name, value) in fields {
            rows.push(vec![
                format!("{label} {}", name.replace('_', " ")),
                present(value),
            ]);
        }
    } else {
        rows.push(vec![label.into(), "Unknown".into()]);
    }
}

fn present(value: &Value) -> String {
    match value {
        Value::Null => "Unknown".into(),
        Value::String(value) => value.clone(),
        value @ (Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_)) => {
            value.to_string()
        }
    }
}
