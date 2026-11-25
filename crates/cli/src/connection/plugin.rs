#![doc = r" Plugin connection configure: the endpoint, CA and options its connector takes."]

use clams_engine::{LocalEngine, connections::PluginSetup};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::ConnectionKind;

use super::configure::{Configured, configured_status_json, read_configured_status, render};
use super::credential_files;
use crate::{
    args::connection::configure::ConfigureArgs,
    storage::{CliResult, Output},
};

#[doc = r" Replaces the endpoint, CA and options of the plugin connection `connection`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects --config, --pairing-file and credential files other than --ca-file before anything"]
#[doc = r" is read, and returns the engine's refusal of settings the connector's manifest does not"]
#[doc = r" accept; nothing is written on error."]
pub(super) fn configure(
    mut engine: LocalEngine,
    connection: ConnectionId,
    args: &ConfigureArgs,
) -> CliResult<Output> {
    let kind = ConnectionKind::Plugin;
    if args.config.is_some() {
        return Err("plugin connections are configured with --endpoint, --ca-file and --option, not a settings file; remove --config".into());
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
    let root_revision =
        engine.configure_plugin_connection(connection, &crate::args::plugins_dir(), &setup)?;
    render(
        "clams.connection-configure.v1",
        connection,
        root_revision,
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
            "Configured plugin connection {connection} at revision {}; its next sync uses the new endpoint and options",
            status.configuration_revision.0
        ),
        status: configured_status_json(&status),
        extras: Vec::new(),
    })
}
