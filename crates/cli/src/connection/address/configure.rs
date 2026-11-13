#![doc = r" Configuring an address connection."]

use super::{config, read_status, status_json};
use crate::connection::configure::{Configured, configure_family};
use crate::storage::{CliResult, Output};
use clams_engine::LocalEngine;
use clams_engine::connections::ConfigureAddressConnectionRequest;
use clams_ledger::ConnectionId;
use std::path::Path;

pub(in crate::connection) fn configure(
    engine: &mut LocalEngine,
    connection: ConnectionId,
    config: &Path,
) -> CliResult<Output> {
    configure_family(
        engine,
        connection,
        config::read(config)?,
        |engine, connection, configuration| {
            engine.configure_address_connection(&ConfigureAddressConnectionRequest {
                connection_id: connection,
                configuration,
            })
        },
        read_status,
        |status, connection| Configured {
            message: format!(
                "Configured Address connection {} at revision {}; ready to sync",
                connection, status.configuration_revision.0,
            ),
            status: status_json(status),
            extras: vec![],
        },
    )
}
