#![doc = r" Plugin connection update: partial endpoint, CA and option updates with dry-run support."]

use clams_engine::{LocalEngine, connections::PluginSetup};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::ConnectionKind;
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
    mut engine: LocalEngine,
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
    let setup = PluginSetup {
        endpoint: args.endpoint.clone(),
        options: args.options.clone(),
        ca: credential_files::read(&args.credentials, kind)?.ca,
    };
    let mut root_revision = engine.update_plugin_connection(
        connection,
        &crate::args::plugins_dir(),
        &setup,
        args.dry_run,
    )?;
    if args.dry_run {
        return render_update(
            connection,
            label,
            root_revision,
            WriteStatus::DryRun { would_change: true },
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

#[doc = r" Describes the configured plugin connection `connection`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error when its status cannot be read."]
pub(super) fn configured(engine: &LocalEngine, connection: ConnectionId) -> CliResult<Configured> {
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
