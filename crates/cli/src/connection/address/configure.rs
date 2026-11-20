#![doc = r" Reading address settings and describing the configured connection."]

use super::{read_status, status_json};
use crate::connection::configure::Configured;
use crate::storage::CliResult;
use clams_engine::LocalEngine;
use clams_engine::connections::ConnectionSetup;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::catalogue::{OnchainChain, SuppliedAddressConfiguration};
use std::path::Path;

pub(in crate::connection) fn setup(
    engine: &LocalEngine,
    config: &Path,
) -> CliResult<ConnectionSetup> {
    let supplied: SuppliedAddressConfiguration =
        crate::connection::config_file::read(config, "address", "Address")?;
    let source_id = crate::connection::config_file::settings_source_id(
        engine,
        supplied.source_id.as_deref(),
        OnchainChain::Bitcoin,
    )?;
    Ok(ConnectionSetup::Address(supplied.with_source(source_id)))
}

pub(in crate::connection) fn configured(
    engine: &LocalEngine,
    connection: ConnectionId,
) -> CliResult<Configured> {
    let status = read_status(engine, connection)?;
    Ok(Configured {
        message: format!(
            "Configured Address connection {} at revision {}; ready to sync",
            connection, status.configuration_revision.0,
        ),
        status: status_json(&status),
        extras: vec![],
    })
}
