#![doc = r" Reading LND settings and describing the configured connection."]

use super::{config, read_status, status_json, transport_name};
use crate::connection::configure::{Configured, require_connection};
use crate::storage::CliResult;
use clams_engine::LocalEngine;
use clams_engine::connections::ConnectionSetup;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::catalogue::ConnectionSettings;
use serde_json::json;
use std::path::Path;

pub(in crate::connection) fn setup(
    engine: &LocalEngine,
    config: &Path,
) -> CliResult<ConnectionSetup> {
    Ok(ConnectionSetup::Lnd(config::read(engine, config)?))
}

pub(in crate::connection) fn configured(
    engine: &LocalEngine,
    connection: ConnectionId,
) -> CliResult<Configured> {
    let settings = require_connection(engine, connection)?
        .configuration
        .and_then(|record| record.configuration.settings);
    let Some(ConnectionSettings::Lnd(settings)) = settings else {
        return Err("LND connection has no settings; run connection configure first".into());
    };
    let transport = transport_name(settings.transport);
    let status = read_status(engine, connection)?;
    Ok(Configured {
        message: format!(
            "Configured LND {} connection {} at revision {}; ready to sync",
            transport, connection, status.configuration_revision.0,
        ),
        status: status_json(&status),
        extras: vec![("transport", json!(transport.to_ascii_lowercase()))],
    })
}
