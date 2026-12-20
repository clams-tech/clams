#![doc = "Safe existing sync, non-secret settings and chain archive summaries for stored connections."]

use crate::storage::CliResult;
use bitcoin::{BlockHash, hashes::Hash as _};
use clams_engine::api::{ConnectionKind, catalogue::ConnectionSettings};
use clams_engine::connections::chain_sync::Coverage;
use clams_engine::{Engine, EngineRead};
use clams_ledger::{ConnectionId, OnchainSourceId, Timestamp};
use serde_json::{Value, json};

#[doc = "Non-secret operational summary of stored settings; never exposes keys, descriptors, relays or credentials."]
pub(super) fn safe_settings(
    read: &EngineRead<'_>,
    id: ConnectionId,
    settings: &ConnectionSettings,
) -> CliResult<Value> {
    Ok(match settings {
        ConnectionSettings::CoreLn(value) => json!({
            "transport": value.transport,
            "endpoint": value.endpoint,
            "node_id": value.node_id.to_string(),
            "onchain_source_id": value.onchain_source_id.to_string(),
            "onchain_source_label": onchain_source_label(read, value.onchain_source_id)?,
        }),
        ConnectionSettings::Lnd(value) => json!({
            "transport": value.transport,
            "endpoint": value.endpoint,
            "node_id": value.node_id.to_string(),
            "onchain_source_id": value.onchain_source_id.to_string(),
            "onchain_source_label": onchain_source_label(read, value.onchain_source_id)?,
        }),
        ConnectionSettings::Nwc(value) => json!({
            "relay_count": value.relays.len(),
        }),
        ConnectionSettings::Phoenixd(value) => json!({
            "endpoint": value.endpoint,
            "node_id": value.node_id.to_string(),
            "history_from_millis": value.history_from_millis,
        }),
        ConnectionSettings::BitcoinAddress(value) => wallet_safe_settings(
            read,
            value.source_id,
            "address_count",
            value.addresses.len(),
            settings,
        )?,
        ConnectionSettings::BitcoinXpub(value) => {
            let mut settings_obj = wallet_safe_settings(
                read,
                value.source_id,
                "definition_count",
                value.definitions.len(),
                settings,
            )?;
            let mut script_types: Vec<&str> = Vec::new();
            for def in &value.definitions {
                let name = def.script_type.as_str();
                if !script_types.contains(&name) {
                    script_types.push(name);
                }
            }
            if let Some(map) = settings_obj.as_object_mut() {
                map.insert("script_types".to_owned(), json!(script_types));
            }
            settings_obj
        }
        ConnectionSettings::BitcoinDescriptor(value) => wallet_safe_settings(
            read,
            value.source_id,
            "definition_count",
            value.definitions.len(),
            settings,
        )?,
        ConnectionSettings::LiquidDescriptor(value) => wallet_safe_settings(
            read,
            value.source_id,
            "member_count",
            value.members.len(),
            settings,
        )?,
        ConnectionSettings::Custom(value) => json!({
            "mapping_bytes": value.mapping.len(),
        }),
        ConnectionSettings::Plugin(value) => json!({
            "plugin_id": read.connection_plugin_id(id)?,
            "endpoint": value.endpoint,
            "endpoint_configured": value.endpoint.is_some(),
            "option_keys": value.options.keys().collect::<Vec<_>>(),
        }),
        _ => Value::Null,
    })
}

fn wallet_safe_settings(
    read: &EngineRead<'_>,
    source_id: OnchainSourceId,
    count_key: &str,
    count: usize,
    settings: &ConnectionSettings,
) -> CliResult<Value> {
    let scope = crate::connection::scan_scope::for_settings(settings);
    let mut map = serde_json::Map::new();
    map.insert("source_id".to_owned(), json!(source_id.to_string()));
    map.insert(
        "source_label".to_owned(),
        json!(onchain_source_label(read, source_id)?),
    );
    map.insert(count_key.to_owned(), json!(count));
    map.insert(
        "scan_scope".to_owned(),
        json!(scope.as_ref().map(|(s, _, _)| s)),
    );
    map.insert(
        "scan_scope_summary".to_owned(),
        json!(scope.as_ref().map(|(_, text, _)| text)),
    );
    Ok(Value::Object(map))
}

fn onchain_source_label(read: &EngineRead<'_>, id: OnchainSourceId) -> CliResult<Option<String>> {
    Ok(read
        .onchain_source(id)?
        .map(|record| record.definition.label))
}

pub(super) fn sync_status(
    read: &EngineRead<'_>,
    id: ConnectionId,
    settings: &ConnectionSettings,
) -> CliResult<Value> {
    Ok(match settings {
        ConnectionSettings::CoreLn(_) => {
            read.core_ln_sync_status(id)?.map_or(Value::Null, |status| {
                super::super::core_ln::status_json(&status)
            })
        }
        ConnectionSettings::Lnd(_) => read.lnd_sync_status(id)?.map_or(Value::Null, |status| {
            super::super::lnd::status_json(&status)
        }),
        ConnectionSettings::Nwc(_) => format_nwc_sync_status(read.nwc_sync_status(id)?)?,
        ConnectionSettings::Phoenixd(_) => {
            format_phoenixd_sync_status(read.phoenixd_sync_status(id)?)?
        }
        ConnectionSettings::LiquidDescriptor(_) => read
            .liquid_descriptor_sync_status(id)?
            .map_or(Value::Null, |status| {
                super::super::liquid_descriptor::status_json(&status)
            }),
        ConnectionSettings::BitcoinAddress(_)
        | ConnectionSettings::BitcoinXpub(_)
        | ConnectionSettings::BitcoinDescriptor(_)
        | ConnectionSettings::Custom(_)
        | ConnectionSettings::Plugin(_)
        | _ => Value::Null,
    })
}

#[doc = "The connection's network: from its settings, for NWC and Liquid the network the source last reported (the Liquid genesis hash), and for Custom the network its imports bound; null before the first sync or import."]
pub(super) fn network(
    read: &EngineRead<'_>,
    id: ConnectionId,
    settings: &ConnectionSettings,
) -> CliResult<Value> {
    Ok(match settings {
        ConnectionSettings::CoreLn(value) => serde_json::to_value(value.network)?,
        ConnectionSettings::Lnd(value) => serde_json::to_value(value.network)?,
        ConnectionSettings::Nwc(_) => serde_json::to_value(read.nwc_network(id)?)?,
        ConnectionSettings::Phoenixd(value) => serde_json::to_value(value.network)?,
        ConnectionSettings::LiquidDescriptor(_) => {
            let value = read
                .liquid_genesis(id)?
                .map(|genesis| display_liquid_genesis(&genesis.to_string()));
            serde_json::to_value(value)?
        }
        ConnectionSettings::BitcoinAddress(value) => serde_json::to_value(value.network)?,
        ConnectionSettings::BitcoinXpub(value) => serde_json::to_value(value.network)?,
        ConnectionSettings::BitcoinDescriptor(value) => serde_json::to_value(value.network)?,
        ConnectionSettings::Custom(_) => serde_json::to_value(read.statement_network(id)?)?,
        ConnectionSettings::Plugin(_) | _ => Value::Null,
    })
}

fn display_liquid_genesis(raw: &str) -> String {
    let named = clams_engine::api::catalogue::liquid_network_name(raw);
    match named.strip_prefix("liquid:") {
        Some(stripped) => stripped.to_owned(),
        None => named,
    }
}

#[doc = "The network bound to an unconfigured offline node connection by its imports, if any."]
pub(super) fn unconfigured_network(
    read: &EngineRead<'_>,
    id: ConnectionId,
    kind: ConnectionKind,
) -> CliResult<Value> {
    Ok(match kind {
        ConnectionKind::Lnd | ConnectionKind::CoreLn => {
            serde_json::to_value(read.stored_bitcoin_network(id)?)?
        }
        ConnectionKind::Nwc
        | ConnectionKind::XPub
        | ConnectionKind::Descriptor
        | ConnectionKind::Address
        | ConnectionKind::Phoenix
        | ConnectionKind::Custom
        | ConnectionKind::River
        | ConnectionKind::LiquidDescriptor
        | ConnectionKind::Phoenixd
        | ConnectionKind::Plugin
        | _ => Value::Null,
    })
}

pub(super) fn archive(engine: &Engine, id: ConnectionId, kind: ConnectionKind) -> CliResult<Value> {
    if !matches!(
        kind,
        ConnectionKind::Address | ConnectionKind::XPub | ConnectionKind::Descriptor
    ) {
        return Ok(Value::Null);
    }
    let Some(status) = engine.chain_archive_status(id)? else {
        return Ok(Value::Null);
    };
    let completed_at = status
        .completed_at
        .map(i64::try_from)
        .transpose()?
        .and_then(|secs| Timestamp::from_timestamp(secs, 0))
        .map(clams_ledger::Timestamp::to_rfc3339);
    Ok(json!({
        "coverage": match status.coverage { Coverage::Complete => "complete", Coverage::Partial => "partial" },
        "stop_reason": status.stop_reason.as_str(),
        "completed_at": completed_at,
        "tip": status.tip.map(|tip| json!({"height": tip.height, "hash": BlockHash::from_byte_array(tip.hash).to_string()})),
        "watched_script_count": status.watched_scripts,
        "transaction_count": status.transactions,
    }))
}

fn format_nwc_sync_status(
    status: Option<clams_engine::connections::NwcSyncStatus>,
) -> CliResult<Value> {
    let mut value = serde_json::to_value(status)?;
    if let Some(obj) = value.as_object_mut()
        && let Some(secs) = obj.get("cursor_created_at").and_then(Value::as_u64)
        && let Ok(secs) = i64::try_from(secs)
        && let Some(ts) = Timestamp::from_timestamp(secs, 0)
    {
        obj.insert("cursor_created_at".to_owned(), json!(ts.to_rfc3339()));
    }
    Ok(value)
}

fn format_phoenixd_sync_status(
    status: Option<clams_engine::connections::PhoenixdSyncStatus>,
) -> CliResult<Value> {
    let mut value = serde_json::to_value(status)?;
    if let Some(obj) = value.as_object_mut() {
        for field in ["incoming_cursor_millis", "outgoing_cursor_millis"] {
            if let Some(millis) = obj.get(field).and_then(Value::as_u64)
                && let Ok(millis) = i64::try_from(millis)
                && let Some(ts) = Timestamp::from_timestamp_millis(millis)
            {
                obj.insert(field.to_owned(), json!(ts.to_rfc3339()));
            }
        }
    }
    Ok(value)
}
