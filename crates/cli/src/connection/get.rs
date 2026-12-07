#![doc = "Offline connection summaries with shared identity presentation and safe stored status."]

mod summary;

use clams_engine::api::{ConnectionKind, ConnectionState};
use serde_json::{Value, json};

use super::{display, selector};
use crate::{
    args::connection::get::GetArgs,
    storage::{CliResult, Output, output},
    table,
};

pub(super) fn run(args: &GetArgs) -> CliResult<Output> {
    let engine = crate::book::open()?;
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
    let safe_settings = match settings {
        Some(settings) => summary::safe_settings(&read, id, settings)?,
        None => Value::Null,
    };
    let presence = read.connection_material_presence(id, descriptor.connection.kind)?;
    let last_sync_error = read.connection_last_sync_error(id)?;
    let archive = summary::archive(&engine, id, descriptor.connection.kind)?;
    let network = match settings {
        Some(settings) => summary::network(&read, id, settings)?,
        None => summary::unconfigured_network(&read, id, descriptor.connection.kind)?,
    };
    let label_str = configuration.map(|record| record.configuration.label.as_str());
    let next_command = next_action(
        id,
        label_str,
        descriptor.connection.kind,
        active,
        settings.is_some(),
        presence.credential_saved,
        &last_sync,
    );
    let last_sync_error_at = last_sync_error
        .as_ref()
        .and_then(|(_, secs)| clams_ledger::Timestamp::from_timestamp(*secs, 0))
        .map(clams_ledger::Timestamp::to_rfc3339);
    let value = json!({
        "schema": "clams.connection-get.v1",
        "connection_id": id.to_string(),
        "kind": descriptor.connection.kind,
        "state": descriptor.connection.state,
        "label": configuration.map(|record| &record.configuration.label),
        "configured": settings.is_some(),
        "network": network,
        "settings": safe_settings,
        "credentials_saved": presence.credential_saved,
        "ca_saved": presence.ca_saved,
        "rpc_cookie_saved": presence.rpc_cookie_saved,
        "binding": {
            "connection_generation": descriptor.connection.generation,
            "configuration_revision": configuration.map(|record| record.revision),
            "data_revision": read.connection_data_revision(id)?,
        },
        "last_sync": last_sync.time().map(crate::display::source_rfc3339),
        "last_sync_error": last_sync_error.as_ref().map(|(msg, _)| msg),
        "last_sync_error_at": last_sync_error_at,
        "sync_status": sync_status,
        "archive": archive,
        "next_command": next_command,
    });
    let bytes = u64::try_from(serde_json::to_vec(&value)?.len())?;
    if bytes > args.max_bytes {
        return Err(format!("inspection summary requires {bytes} JSON bytes, exceeding --max-bytes {}; increase --max-bytes", args.max_bytes).into());
    }
    let identity = display::human_row(&descriptor, last_sync);
    let rows = human_rows(HumanSummaryInput {
        identity,
        configured: settings.is_some(),
        network: &network,
        presence,
        last_sync_error: last_sync_error.as_ref().map(|(msg, _)| msg.as_str()),
        last_sync_error_at: last_sync_error_at.as_deref(),
        summaries: &[
            ("Settings", &safe_settings),
            ("Sync", &sync_status),
            ("Archive", &archive),
        ],
        next_command: next_command.as_deref(),
    });
    output(table::fields(&rows), value)
}

struct HumanSummaryInput<'a> {
    identity: Vec<String>,
    configured: bool,
    network: &'a Value,
    presence: clams_engine::connections::ConnectionMaterialPresence,
    last_sync_error: Option<&'a str>,
    last_sync_error_at: Option<&'a str>,
    summaries: &'a [(&'static str, &'a Value)],
    next_command: Option<&'a str>,
}

fn human_rows(input: HumanSummaryInput<'_>) -> Vec<Vec<String>> {
    let mut rows = display::HEADINGS
        .into_iter()
        .zip(input.identity)
        .map(|(name, value)| vec![name.to_owned(), value])
        .collect::<Vec<_>>();
    rows.push(vec![
        "Configured for sync".into(),
        input.configured.to_string(),
    ]);
    rows.push(vec!["Network".into(), present(input.network)]);
    if let Some(saved) = input.presence.credential_saved {
        rows.push(vec!["Credentials saved".into(), saved.to_string()]);
    }
    if input.presence.ca_saved {
        rows.push(vec!["Custom CA saved".into(), "true".into()]);
    }
    if let Some(message) = input.last_sync_error {
        rows.push(vec!["Last sync error".into(), message.to_owned()]);
        if let Some(at) = input.last_sync_error_at {
            rows.push(vec!["Last sync error at".into(), at.to_owned()]);
        }
    }
    for &(label, summary) in input.summaries {
        append_summary(&mut rows, label, summary);
    }
    if let Some(command) = input.next_command {
        rows.push(vec!["Next".into(), command.to_owned()]);
    }
    rows
}

fn next_action(
    id: clams_ledger::ConnectionId,
    label: Option<&str>,
    kind: ConnectionKind,
    active: bool,
    configured: bool,
    credential_saved: Option<bool>,
    last_sync: &clams_engine::connections::LastSync,
) -> Option<String> {
    if !active {
        return None;
    }
    let selector = match label {
        Some(name) if !name.is_empty() => {
            if name.chars().any(char::is_whitespace) {
                format!("\"{}\"", name.replace('"', "\\\""))
            } else {
                name.to_owned()
            }
        }
        _ => id.to_string(),
    };
    if !kind.has_configure_command() {
        return Some(format!("clams connection import {selector} --help"));
    }
    if !configured {
        return Some(format!("clams connection update {selector} --help"));
    }
    if kind == ConnectionKind::Plugin && credential_saved == Some(false) {
        return Some(format!("clams connection authorize {selector}"));
    }
    if matches!(
        kind,
        ConnectionKind::CoreLn
            | ConnectionKind::Lnd
            | ConnectionKind::Nwc
            | ConnectionKind::Phoenixd
    ) && credential_saved == Some(false)
    {
        return Some(format!("clams connection update {selector} --help"));
    }
    if last_sync.time().is_none() {
        return Some(format!("clams connection sync {selector}"));
    }
    None
}

fn append_summary(rows: &mut Vec<Vec<String>>, label: &str, value: &Value) {
    if let Some(fields) = value.as_object() {
        let has_scan_summary = fields.contains_key("scan_scope_summary");
        for (name, value) in fields {
            if name == "scan_scope" && has_scan_summary {
                continue;
            }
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
        Value::Bool(flag) => flag.to_string(),
        Value::Number(num) => num.to_string(),
        Value::Array(items) => {
            if items.is_empty() {
                "none".into()
            } else {
                items.iter().map(present).collect::<Vec<_>>().join(", ")
            }
        }
        Value::Object(map) => {
            if map.is_empty() {
                "none".into()
            } else {
                map.iter()
                    .map(|(k, v)| format!("{k}={}", present(v)))
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        }
    }
}
