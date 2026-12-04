#![doc = "Safe connection identity and last-sync presentation shared by listing and inspection."]

use crate::storage::CliResult;
use clams_engine::api::{
    ConnectionState,
    catalogue::{ConnectionConfigurationRecord, ConnectionSettings},
};
use clams_engine::{
    EngineRead,
    connections::{ConnectionDescriptor, LastSync},
};
use clams_ledger::Timestamp;
use serde_json::{Map, Value, json};

#[doc = "Column headings of a connection's identity, in listing order."]
pub(super) const HEADINGS: [&str; 5] = ["Label", "Kind", "State", "Last sync", "ID"];

#[doc = "One connection under [`HEADINGS`]: its label, kind, state, last sync and, last, its ID."]
pub(super) fn human_row(descriptor: &ConnectionDescriptor, last_sync: LastSync) -> Vec<String> {
    let label = descriptor
        .configuration
        .as_ref()
        .map_or("(no label)", |record| record.configuration.label.as_str());
    let state = match descriptor.connection.state {
        ConnectionState::Active => "active",
        ConnectionState::Deleted => "deleted",
        _ => "unknown",
    };
    let last_sync = match last_sync {
        LastSync::Never => "never".to_owned(),
        LastSync::NotRecorded => "not recorded".to_owned(),
        LastSync::At(time) => match Timestamp::from_timestamp(time.seconds(), time.nanoseconds()) {
            Some(timestamp) => crate::display::utc(timestamp),
            None => format!("Unix {}.{:09}", time.seconds(), time.nanoseconds()),
        },
        _ => "unknown".to_owned(),
    };
    vec![
        label.to_owned(),
        descriptor.connection.kind.as_str().to_owned(),
        state.to_owned(),
        last_sync,
        descriptor.connection.id.to_string(),
    ]
}

const fn settings_kind_name(settings: &ConnectionSettings) -> &'static str {
    match settings {
        ConnectionSettings::BitcoinAddress(_) => "bitcoin_address",
        ConnectionSettings::BitcoinXpub(_) => "bitcoin_xpub",
        ConnectionSettings::BitcoinDescriptor(_) => "bitcoin_descriptor",
        ConnectionSettings::Nwc(_) => "nwc",
        ConnectionSettings::CoreLn(_) => "core_ln",
        ConnectionSettings::Lnd(_) => "lnd",
        ConnectionSettings::Phoenixd(_) => "phoenixd",
        ConnectionSettings::LiquidDescriptor(_) => "liquid_descriptor",
        ConnectionSettings::Plugin(_) => "plugin",
        ConnectionSettings::Custom(_) => "custom",
        _ => "other",
    }
}

pub(super) fn display_descriptor(
    read: &EngineRead<'_>,
    descriptor: &ConnectionDescriptor,
) -> CliResult<(Value, LastSync)> {
    let mut item = Map::from_iter([
        ("id".to_owned(), json!(descriptor.connection.id.to_string())),
        ("kind".to_owned(), json!(descriptor.connection.kind)),
        ("state".to_owned(), json!(descriptor.connection.state)),
        (
            "generation".to_owned(),
            json!(descriptor.connection.generation),
        ),
    ]);
    let synced_at = if let Some(record) = descriptor.configuration.as_ref() {
        let settings_kind = record
            .configuration
            .settings
            .as_ref()
            .map(settings_kind_name);
        let synced_at = last_sync(read, descriptor.connection.id, record)?;
        item.insert("label".into(), json!(record.configuration.label));
        item.insert(
            "config_reference".into(),
            json!(record.configuration.config_reference),
        );
        item.insert(
            "source_override".into(),
            json!(record.configuration.source_override),
        );
        item.insert("settings_kind".into(), json!(settings_kind));
        item.insert("revision".into(), json!(record.revision));
        item.insert(
            "data_revision".into(),
            json!(read.connection_data_revision(descriptor.connection.id)?),
        );
        item.insert(
            "last_sync".into(),
            json!(synced_at.time().map(crate::display::source_rfc3339)),
        );
        if matches!(
            record.configuration.settings.as_ref(),
            Some(ConnectionSettings::Nwc(_))
        ) {
            let status = read
                .nwc_sync_status(descriptor.connection.id)?
                .ok_or("configured NWC status is unavailable")?;
            item.insert("nwc_sync_status".into(), serde_json::to_value(status)?);
        }
        synced_at
    } else {
        let synced_at = read.connection_last_sync(descriptor.connection.id)?;
        item.insert("label".into(), Value::Null);
        item.insert("config_reference".into(), Value::Null);
        item.insert("source_override".into(), Value::Null);
        item.insert("settings_kind".into(), Value::Null);
        item.insert("revision".into(), Value::Null);
        item.insert("data_revision".into(), Value::Null);
        item.insert(
            "last_sync".into(),
            json!(synced_at.time().map(crate::display::source_rfc3339)),
        );
        synced_at
    };
    Ok((Value::Object(item), synced_at))
}

pub(crate) fn last_sync(
    read: &EngineRead<'_>,
    connection: clams_ledger::ConnectionId,
    record: &ConnectionConfigurationRecord,
) -> CliResult<LastSync> {
    let recorded = match record.configuration.settings.as_ref() {
        Some(ConnectionSettings::CoreLn(_)) => {
            read.core_ln_sync_status(connection)?
                .ok_or("configured Core Lightning status is unavailable")?
                .last_sync
        }
        Some(ConnectionSettings::Lnd(_)) => {
            read.lnd_sync_status(connection)?
                .ok_or("configured LND status is unavailable")?
                .last_sync
        }
        Some(ConnectionSettings::LiquidDescriptor(_)) => {
            read.liquid_descriptor_sync_status(connection)?
                .ok_or("configured Liquid status is unavailable")?
                .last_sync
        }
        _ => return Ok(read.connection_last_sync(connection)?),
    };
    Ok(LastSync::recorded(recorded))
}
