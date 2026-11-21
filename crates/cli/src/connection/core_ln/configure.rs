#![doc = r" Reading Core Lightning settings and describing the configured connection."]

use super::{config, read_status, status_json};
use crate::connection::configure::Configured;
use crate::storage::CliResult;
use clams_engine::LocalEngine;
use clams_engine::connections::ConnectionSetup;
use clams_ledger::ConnectionId;
use std::path::Path;

pub(in crate::connection) fn setup(
    engine: &LocalEngine,
    config: &Path,
) -> CliResult<ConnectionSetup> {
    Ok(ConnectionSetup::CoreLn(config::read(engine, config)?))
}

pub(in crate::connection) fn configured(
    engine: &LocalEngine,
    connection: ConnectionId,
) -> CliResult<Configured> {
    let status = read_status(engine, connection)?;
    Ok(Configured {
        message: format!(
            "Configured Core Lightning connection {} at revision {}; ready to sync",
            connection, status.configuration_revision.0,
        ),
        status: status_json(&status),
        extras: vec![],
    })
}
