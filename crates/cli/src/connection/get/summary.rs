#![doc = "Safe existing sync, non-secret settings and chain archive summaries for stored connections."]

use crate::storage::CliResult;
use bitcoin::{BlockHash, hashes::Hash as _};
use clams_engine::api::{ConnectionKind, catalogue::ConnectionSettings};
use clams_engine::connections::chain_sync::Coverage;
use clams_engine::{Engine, EngineRead};
use clams_ledger::{ConnectionId, OnchainSourceId, Timestamp};
use serde_json::{Value, json};

#[doc = "Non-secret operational summary of stored settings; never exposes keys, descriptors, endpoints, relays, node IDs or credentials."]
pub(super) fn safe_settings(
    read: &EngineRead<'_>,
    id: ConnectionId,
    settings: &ConnectionSettings,
) -> CliResult<Value> {
    Ok(match settings {
        ConnectionSettings::CoreLn(value) => json!({
            "transport": value.transport,
            "onchain_source_id": value.onchain_source_id.to_string(),
            "onchain_source_label": onchain_source_label(read, value.onchain_source_id)?,
        }),
        ConnectionSettings::Lnd(value) => json!({
            "transport": value.transport,
            "onchain_source_id": value.onchain_source_id.to_string(),
            "onchain_source_label": onchain_source_label(read, value.onchain_source_id)?,
        }),
        ConnectionSettings::Nwc(value) => json!({
            "relay_count": value.relays.len(),
        }),
        ConnectionSettings::Phoenixd(value) => json!({
            "history_from_millis": value.history_from_millis,
        }),
        ConnectionSettings::BitcoinAddress(value) => json!({
            "source_id": value.source_id.to_string(),
            "source_label": onchain_source_label(read, value.source_id)?,
            "address_count": value.addresses.len(),
        }),
        ConnectionSettings::BitcoinXpub(value) => json!({
            "source_id": value.source_id.to_string(),
            "source_label": onchain_source_label(read, value.source_id)?,
            "definition_count": value.definitions.len(),
        }),
        ConnectionSettings::BitcoinDescriptor(value) => json!({
            "source_id": value.source_id.to_string(),
            "source_label": onchain_source_label(read, value.source_id)?,
            "definition_count": value.definitions.len(),
        }),
        ConnectionSettings::LiquidDescriptor(value) => json!({
            "source_id": value.source_id.to_string(),
            "source_label": onchain_source_label(read, value.source_id)?,
            "member_count": value.members.len(),
        }),
        ConnectionSettings::Custom(value) => json!({
            "mapping_bytes": value.mapping.len(),
        }),
        ConnectionSettings::Plugin(value) => json!({
            "plugin_id": read.connection_plugin_id(id)?,
            "endpoint_configured": value.endpoint.is_some(),
            "option_keys": value.options.keys().collect::<Vec<_>>(),
        }),
        _ => Value::Null,
    })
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
        ConnectionSettings::Nwc(_) => serde_json::to_value(read.nwc_sync_status(id)?)?,
        ConnectionSettings::Phoenixd(_) => serde_json::to_value(read.phoenixd_sync_status(id)?)?,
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
            serde_json::to_value(read.liquid_genesis(id)?.map(|genesis| genesis.to_string()))?
        }
        ConnectionSettings::BitcoinAddress(value) => serde_json::to_value(value.network)?,
        ConnectionSettings::BitcoinXpub(value) => serde_json::to_value(value.network)?,
        ConnectionSettings::BitcoinDescriptor(value) => serde_json::to_value(value.network)?,
        ConnectionSettings::Custom(_) => serde_json::to_value(read.statement_network(id)?)?,
        ConnectionSettings::Plugin(_) | _ => Value::Null,
    })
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
