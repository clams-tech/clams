#![doc = "Safe connection identity and last-sync presentation shared by listing and inspection."]

use crate::storage::CliResult;
use clams_engine::{
    EngineRead,
    connections::{ConnectionDescriptor, LastSync},
};
use clams_ledger::{DateTime, Utc};
use clams_storage_sqlite::api::catalogue::ConnectionSettings;
use serde_json::Value;

#[doc = "Column headings of a connection's identity, in listing order."]
pub(super) const HEADINGS: [&str; 5] = ["Label", "Kind", "State", "Last sync", "ID"];

#[doc = "One connection under [`HEADINGS`]: its label, kind, state, last sync and, last, its ID."]
pub(super) fn human_row(descriptor: &ConnectionDescriptor, last_sync: LastSync) -> Vec<String> {
    let label = descriptor
        .configuration
        .as_ref()
        .map_or("(no label)", |record| record.configuration.label.as_str());
    let state = match descriptor.connection.state {
        clams_storage_sqlite::api::ConnectionState::Active => "active",
        clams_storage_sqlite::api::ConnectionState::Deleted => "deleted",
    };
    let last_sync = match last_sync {
        LastSync::Never => "never".to_owned(),
        LastSync::NotRecorded => "not recorded".to_owned(),
        LastSync::At(time) => {
            match DateTime::<Utc>::from_timestamp(time.seconds(), time.nanoseconds()) {
                Some(date) => crate::display::utc(date),
                None => format!("Unix {}.{:09}", time.seconds(), time.nanoseconds()),
            }
        }
    };
    vec![
        label.to_owned(),
        descriptor.connection.kind.as_str().to_owned(),
        state.to_owned(),
        last_sync,
        descriptor.connection.id.to_string(),
    ]
}

pub(super) fn display_descriptor(
    read: &EngineRead<'_>,
    descriptor: &ConnectionDescriptor,
) -> CliResult<(Value, LastSync)> {
    let mut synced_at = LastSync::NotRecorded;
    let configuration = match descriptor.configuration.as_ref() {
        None => None,
        Some(record) => {
            let settings_kind = match record.configuration.settings.as_ref() {
                None => None,
                Some(settings) => Some(match settings {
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
                }),
            };
            let mut configuration = ::serde_json::json!({
                "configuration": {
                    "connection_id": record.configuration.connection_id.to_string(),
                    "label": record.configuration.label,
                    "config_reference": record.configuration.config_reference,
                    "source_override": record.configuration.source_override,
                    "settings_kind": settings_kind,
                },
                "revision": record.revision,
                "data_revision": read.connection_data_revision(descriptor.connection.id)?,
            });
            synced_at = last_sync(read, descriptor.connection.id, record)?;
            configuration
                .as_object_mut()
                .ok_or("invalid connection display configuration")?
                .insert("last_sync".into(), serde_json::to_value(synced_at.time())?);
            if matches!(
                record.configuration.settings.as_ref(),
                Some(ConnectionSettings::Nwc(_))
            ) {
                let status = read
                    .nwc_sync_status(descriptor.connection.id)?
                    .ok_or("configured NWC status is unavailable")?;
                configuration
                    .as_object_mut()
                    .ok_or("invalid connection display configuration")?
                    .insert("nwc_sync_status".into(), serde_json::to_value(status)?);
            }
            Some(configuration)
        }
    };
    Ok((
        ::serde_json::json!({ "connection": descriptor.connection, "configuration": configuration }),
        synced_at,
    ))
}

pub(super) fn last_sync(
    read: &EngineRead<'_>,
    connection: clams_ledger::ConnectionId,
    record: &clams_storage_sqlite::api::catalogue::ConnectionConfigurationRecord,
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
