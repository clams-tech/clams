#![doc = r" Reading Liquid descriptor settings and describing the configured connection."]

use super::{read_status, status_json};
use crate::connection::configure::Configured;
use crate::storage::CliResult;
use clams_engine::Engine;
use clams_engine::api::catalogue::{OnchainChain, SuppliedLiquidDescriptorConfiguration};
use clams_engine::connections::ConnectionSetup;
use clams_ledger::ConnectionId;
use std::path::Path;

pub(in crate::connection) fn setup(engine: &Engine, config: &Path) -> CliResult<ConnectionSetup> {
    let supplied: SuppliedLiquidDescriptorConfiguration =
        crate::connection::config_file::read(config, "liquid-descriptor", "Liquid descriptor")?;
    let source_id = crate::connection::config_file::settings_source_id(
        engine,
        supplied.source_id.as_deref(),
        OnchainChain::Liquid,
    )?;
    Ok(ConnectionSetup::LiquidDescriptor(
        supplied.with_source(source_id),
    ))
}

pub(in crate::connection) fn configured(
    engine: &Engine,
    connection: ConnectionId,
) -> CliResult<Configured> {
    let status = read_status(engine, connection)?;
    Ok(Configured {
        message: format!(
            "Configured Liquid descriptor connection {} at revision {}",
            connection, status.configuration_revision.0,
        ),
        status: status_json(&status),
        extras: vec![],
    })
}
