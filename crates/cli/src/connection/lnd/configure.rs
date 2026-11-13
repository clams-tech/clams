#![doc = r" Configuring an LND connection."]

use super::{config, read_status, status_json, transport_name};
use crate::connection::configure::{Configured, configure_family};
use crate::storage::{CliResult, Output};
use clams_engine::LocalEngine;
use clams_engine::connections::ConfigureLndConnectionRequest;
use clams_ledger::ConnectionId;
use serde_json::json;
use std::path::Path;

pub(in crate::connection) fn configure(
    engine: &mut LocalEngine,
    connection: ConnectionId,
    config: &Path,
) -> CliResult<Output> {
    let configuration = config::read(config)?;
    let transport = configuration.transport;
    configure_family(
        engine,
        connection,
        configuration,
        |engine, connection, configuration| {
            engine.configure_lnd_connection(&ConfigureLndConnectionRequest {
                connection_id: connection,
                configuration,
            })
        },
        read_status,
        |status, connection| Configured {
            message: format!(
                "Configured LND {} connection {} at revision {}; ready to sync",
                transport_name(transport),
                connection,
                status.configuration_revision.0,
            ),
            status: status_json(status),
            extras: vec![(
                "transport",
                json!(transport_name(transport).to_ascii_lowercase()),
            )],
        },
    )
}
