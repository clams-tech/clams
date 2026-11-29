#![doc = "Safe existing sync and chain archive summaries selected by stored connection settings."]

use crate::storage::CliResult;
use bitcoin::{BlockHash, hashes::Hash as _};
use clams_engine::connections::chain_sync::Coverage;
use clams_engine::{EngineRead, LocalEngine};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::{ConnectionKind, catalogue::ConnectionSettings};
use serde_json::{Value, json};

pub(super) fn sync_status(
    read: &EngineRead<'_>,
    id: ConnectionId,
    settings: &ConnectionSettings,
) -> CliResult<Value> {
    Ok(match settings {
        ConnectionSettings::CoreLn(_) => serde_json::to_value(read.core_ln_sync_status(id)?)?,
        ConnectionSettings::Lnd(_) => serde_json::to_value(read.lnd_sync_status(id)?)?,
        ConnectionSettings::Nwc(_) => serde_json::to_value(read.nwc_sync_status(id)?)?,
        ConnectionSettings::Phoenixd(_) => serde_json::to_value(read.phoenixd_sync_status(id)?)?,
        ConnectionSettings::LiquidDescriptor(_) => {
            serde_json::to_value(read.liquid_descriptor_sync_status(id)?)?
        }
        ConnectionSettings::BitcoinAddress(_)
        | ConnectionSettings::BitcoinXpub(_)
        | ConnectionSettings::BitcoinDescriptor(_)
        | ConnectionSettings::Plugin(_)
        | ConnectionSettings::Custom(_) => Value::Null,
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
        ConnectionSettings::Plugin(_) => Value::Null,
        ConnectionSettings::Custom(_) => serde_json::to_value(read.statement_network(id)?)?,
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
        ConnectionKind::Custom
        | ConnectionKind::River
        | ConnectionKind::Phoenix
        | ConnectionKind::Phoenixd
        | ConnectionKind::Address
        | ConnectionKind::XPub
        | ConnectionKind::Descriptor
        | ConnectionKind::LiquidDescriptor
        | ConnectionKind::Nwc
        | ConnectionKind::Plugin => Value::Null,
    })
}

pub(super) fn archive(
    engine: &LocalEngine,
    id: ConnectionId,
    kind: ConnectionKind,
) -> CliResult<Value> {
    if !matches!(
        kind,
        ConnectionKind::Address | ConnectionKind::XPub | ConnectionKind::Descriptor
    ) {
        return Ok(Value::Null);
    }
    let Some(status) = engine.chain_archive_status(id)? else {
        return Ok(Value::Null);
    };
    Ok(json!({
        "coverage": match status.coverage { Coverage::Complete => "complete", Coverage::Partial => "partial" },
        "stop_reason": status.stop_reason.as_str(),
        "completed_at": status.completed_at,
        "tip": status.tip.map(|tip| json!({"height": tip.height, "hash": BlockHash::from_byte_array(tip.hash).to_string()})),
        "watched_script_count": status.watched_scripts,
        "transaction_count": status.transactions,
    }))
}
