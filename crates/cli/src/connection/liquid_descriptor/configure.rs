#![doc = r" Configuring a Liquid descriptor connection."]

use super::{read_status, status_json};
use crate::connection::configure::{Configured, configure_family};
use crate::storage::{CliResult, Output};
use clams_engine::LocalEngine;
use clams_engine::connections::ConfigureLiquidDescriptorConnectionRequest;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::catalogue::{OnchainChain, SuppliedLiquidDescriptorConfiguration};
use std::path::Path;

pub(in crate::connection) fn configure(
    engine: &mut LocalEngine,
    connection: ConnectionId,
    config: &Path,
) -> CliResult<Output> {
    let supplied: SuppliedLiquidDescriptorConfiguration =
        crate::connection::config_file::read(config, "Liquid descriptor")?;
    let source_id = crate::connection::config_file::settings_source_id(
        engine,
        supplied.source_id.as_deref(),
        OnchainChain::Liquid,
    )?;
    let configuration = supplied.with_source(source_id);
    configure_family(
        engine,
        connection,
        configuration,
        |engine, connection, configuration| {
            engine.configure_liquid_descriptor_connection(
                &ConfigureLiquidDescriptorConnectionRequest {
                    connection_id: connection,
                    configuration,
                },
            )
        },
        read_status,
        |status, connection| Configured {
            message: format!(
                "Configured Liquid descriptor connection {} at revision {}",
                connection, status.configuration_revision.0,
            ),
            status: status_json(status),
            extras: vec![],
        },
    )
}
