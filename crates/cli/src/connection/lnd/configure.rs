#![doc = r" Reading LND settings and describing the configured connection."]

use super::{config, read_status, status_json, transport_name};
use crate::connection::configure::{Configured, require_connection};
use crate::storage::CliResult;
use clams_engine::Engine;
use clams_engine::api::catalogue::ConnectionSettings;
use clams_engine::connections::ConnectionSetup;
use clams_ledger::ConnectionId;
use serde_json::json;
use std::path::Path;

pub(in crate::connection) fn setup(engine: &Engine, config: &Path) -> CliResult<ConnectionSetup> {
    Ok(ConnectionSetup::Lnd(config::read(engine, config)?))
}

pub(in crate::connection) fn configured(
    engine: &Engine,
    connection: ConnectionId,
) -> CliResult<Configured> {
    let settings = require_connection(engine, connection)?
        .configuration
        .and_then(|record| record.configuration.settings);
    let Some(ConnectionSettings::Lnd(settings)) = settings else {
        return Err("LND connection has no settings; run connection update first".into());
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
