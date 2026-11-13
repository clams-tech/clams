#![doc = r" Phoenixd connection configure and status."]

mod config;

use clams_engine::{
    LocalEngine,
    connections::{ConfigurePhoenixdConnectionRequest, PhoenixdSyncStatus},
};
use clams_ledger::ConnectionId;
use serde_json::{Value, json};

use super::configure::{Configured, configure_family};
use crate::storage::{CliResult, Output};

pub(super) fn configure(
    engine: &mut LocalEngine,
    connection: ConnectionId,
    config: &std::path::Path,
) -> CliResult<Output> {
    configure_family(
        engine,
        connection,
        config::read(config)?,
        |engine, connection, configuration| {
            engine.configure_phoenixd_connection(&ConfigurePhoenixdConnectionRequest {
                connection_id: connection,
                configuration,
            })
        },
        read_status,
        |status, connection| Configured {
            message: format!(
                "Configured Phoenixd connection {} at revision {}; native payments sync from per-direction cursors and publish whole-satoshi journals",
                connection, status.configuration_revision.0,
            ),
            status: status_json(status),
            extras: Vec::new(),
        },
    )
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
