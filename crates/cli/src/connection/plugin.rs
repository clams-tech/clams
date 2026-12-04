#![doc = r" Plugin connection update: partial endpoint, CA and option updates with dry-run support."]

use clams_engine::api::{ConnectionKind, catalogue::ConnectionSettings};
use clams_engine::{Engine, WriteMode, connections::PluginSetup};
use clams_ledger::ConnectionId;
use serde_json::Value;

use super::configure::{Configured, configured_status_json, read_configured_status, render_update};
use super::credential_files;
use crate::{
    args::connection::update::UpdateArgs,
    storage::{CliResult, Output},
    write_status::WriteStatus,
};

#[doc = r" Updates the endpoint, CA, options, or label of the plugin connection `connection`,"]
#[doc = r" preserving omitted endpoint and options."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects --config, --pairing-file and credential files other than --ca-file before anything"]
#[doc = r" is read, and returns the engine's refusal of settings the connector's manifest does not"]
#[doc = r" accept; nothing is written on error."]
pub(super) fn update(
    mut engine: Engine,
    connection: ConnectionId,
    label: &str,
    args: &UpdateArgs,
) -> CliResult<Output> {
    let kind = ConnectionKind::Plugin;
    if args.config.is_some() {
        return Err("plugin connections are updated with --endpoint, --ca-file and --option, not a settings file; remove --config".into());
    }
    if args.pairing_file.is_some() {
        return Err(super::not_accepted(
            "--pairing-file",
            &[ConnectionKind::Nwc],
            kind,
        ));
    }
    credential_files::check(&args.credentials, kind)?;
    let setup = PluginSetup::new()
        .with_endpoint(args.endpoint.clone())
        .with_options(args.options.clone())
        .with_ca(credential_files::read(&args.credentials, kind)?.ca);
    let mode = if args.dry_run {
        WriteMode::DryRun
    } else {
        WriteMode::Apply
    };
    let would_change = plugin_update_would_change(&engine, connection, args, &setup)?;
    let mut root_revision =
        engine.update_plugin_connection(connection, &crate::args::plugins_dir(), &setup, mode)?;
    if args.dry_run {
        return render_update(
            connection,
            label,
            root_revision,
            WriteStatus::DryRun { would_change },
            Configured {
                message: format!(
                    "Dry run: proposed update for plugin connection {connection} is valid; nothing was written"
                ),
                status: Value::Null,
                extras: Vec::new(),
            },
        );
    }
    if let Some(new_label) = args.label.as_deref()
        && engine.rename_connection(connection, new_label)?
    {
        root_revision = engine.read()?.root_info()?.data_revision;
    }
    render_update(
        connection,
        label,
        root_revision,
        WriteStatus::Applied,
        configured(&engine, connection)?,
    )
}

fn plugin_update_would_change(
    engine: &Engine,
    connection: ConnectionId,
    args: &UpdateArgs,
    setup: &PluginSetup,
) -> CliResult<bool> {
    if setup.ca.is_some() {
        return Ok(true);
    }
    let read = engine.read()?;
    let Some(record) = read
        .connection_descriptor(connection)?
        .and_then(|descriptor| descriptor.configuration)
    else {
        return Ok(true);
    };
    let label_changes = args
        .label
        .as_deref()
        .is_some_and(|next| next != record.configuration.label);
    let Some(ConnectionSettings::Plugin(saved)) = record.configuration.settings else {
        return Ok(true);
    };
    let endpoint_changes = setup
        .endpoint
        .as_ref()
        .is_some_and(|next| saved.endpoint.as_ref() != Some(next));
    let options_change = setup.options.iter().any(|entry| {
        entry
            .split_once('=')
            .is_none_or(|(key, value)| saved.options.get(key).map(String::as_str) != Some(value))
    });
    Ok(label_changes || endpoint_changes || options_change)
}

#[doc = r" Describes the configured plugin connection `connection`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error when its status cannot be read."]
pub(super) fn configured(engine: &Engine, connection: ConnectionId) -> CliResult<Configured> {
    let status = read_configured_status(engine, connection, ConnectionKind::Plugin)?;
    Ok(Configured {
        message: format!(
            "Updated plugin connection {connection} at revision {}; its next sync uses the saved endpoint and options",
            status.configuration_revision.0
        ),
        status: configured_status_json(&status),
        extras: Vec::new(),
    })
}
