#![doc = r" Reading Liquid descriptor settings and describing the configured connection."]

use super::{read_status, status_json};
use crate::args::connection::update::UpdateArgs;
use crate::connection::configure::Configured;
use crate::storage::{CliResult, Output, record_output};
use crate::write_status::WriteStatus;
use clams_engine::Engine;
use clams_engine::api::catalogue::{OnchainChain, SuppliedLiquidDescriptorConfiguration};
use clams_engine::connections::ConnectionSetup;
use clams_ledger::ConnectionId;
use serde_json::{Value, json};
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

pub(in crate::connection) fn update_policy_asset(
    mut engine: Engine,
    connection: ConnectionId,
    effective_label: &str,
    args: &UpdateArgs,
) -> CliResult<Output> {
    let raw = args
        .policy_asset
        .as_deref()
        .ok_or("missing --policy-asset")?;
    let parsed = raw.parse().map_err(crate::failure::context(
        "invalid --policy-asset; supply the network's 64-digit hexadecimal asset ID",
    ))?;
    if args.dry_run {
        let rev = engine.preview_liquid_policy_asset(connection, Some(parsed))?;
        return record_output(
            format!(
                "Dry run: proposed policy asset update for liquid-descriptor connection {connection} is valid; nothing was written"
            ),
            WriteStatus::DryRun { would_change: true }.with(json!({
                "schema": "clams.connection-update.v1",
                "connection_id": connection.to_string(),
                "label": effective_label,
                "root_revision": rev.0,
                "configuration": Value::Null,
                "next_command": Value::Null,
            })),
        );
    }
    let mut rev = engine.update_liquid_policy_asset(connection, Some(parsed))?;
    if let Some(label) = args.label.as_deref()
        && engine.rename_connection(connection, label)?
    {
        rev = engine.read()?.root_info()?.data_revision;
    }
    let status = read_status(&engine, connection)?;
    record_output(
        format!(
            "Updated policy asset for liquid-descriptor connection {connection} at revision {}",
            status.configuration_revision.0
        ),
        WriteStatus::Applied.with(json!({
            "schema": "clams.connection-update.v1",
            "connection_id": connection.to_string(),
            "label": effective_label,
            "root_revision": rev.0,
            "configuration": status_json(&status),
            "next_command": format!("clams connection sync {connection}"),
        })),
    )
}
