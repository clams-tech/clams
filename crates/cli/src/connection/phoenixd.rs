#![doc = r" Phoenixd connection configure and status."]

mod config;

use clams_engine::{
    LocalEngine,
    connections::{ConnectionSetup, PhoenixdSyncStatus},
};
use clams_ledger::ConnectionId;
use serde_json::{Value, json};

use super::configure::Configured;
use crate::storage::CliResult;

pub(super) fn setup(config: &std::path::Path) -> CliResult<ConnectionSetup> {
    Ok(ConnectionSetup::Phoenixd(config::read(config)?))
}

pub(super) fn configured(engine: &LocalEngine, connection: ConnectionId) -> CliResult<Configured> {
    let status = read_status(engine, connection)?;
    Ok(Configured {
        message: format!(
            "Configured Phoenixd connection {} at revision {}; native payments sync from per-direction cursors and publish whole-satoshi journals",
            connection, status.configuration_revision.0,
        ),
        status: status_json(&status),
        extras: Vec::new(),
    })
}

fn read_status(engine: &LocalEngine, connection: ConnectionId) -> CliResult<PhoenixdSyncStatus> {
    engine
        .read()?
        .phoenixd_sync_status(connection)?
        .ok_or_else(|| "Phoenixd connection has no settings; run connection configure first".into())
}

fn status_json(status: &PhoenixdSyncStatus) -> Value {
    json!({
        "connection_generation": status.connection_generation,
        "configuration_revision": status.configuration_revision,
        "incoming_cursor_millis": status.incoming_cursor_millis,
        "outgoing_cursor_millis": status.outgoing_cursor_millis,
        "payments": status.payments,
        "coverage": status.coverage,
    })
}
