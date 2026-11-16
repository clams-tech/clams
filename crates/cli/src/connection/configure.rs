#![doc = r" Shared configure flow for connection families."]

use std::{error::Error, path::Path};

use clams_engine::{LocalEngine, LocalEngineFactory, connections::ConnectionDescriptor};
use clams_ledger::ConnectionId;
use clams_ledger::Revision;
use serde::Serialize;
use serde_json::{Value, json};

use super::{
    address, core_ln, liquid_descriptor, lnd, nwc, phoenixd, selector::resolve_connection, wallet,
};
use crate::{
    args::connection::configure::ConfigureArgs,
    storage::{CliResult, Output, record_output},
};
use clams_storage_sqlite::api::ConnectionKind;

#[doc = r" The family-specific parts of a configured-connection output."]
pub(super) struct Configured {
    pub message: String,
    pub status: Value,
    pub extras: Vec<(&'static str, Value)>,
}

#[doc = r" Apply one family's configuration to the accounting root and render the result."]
#[doc = r""]
#[doc = r" `apply` submits the configuration and returns the new root revision; `read_status`"]
#[doc = r" reads the connection afterwards; `describe` renders that status."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error when the engine rejects the configuration, the status cannot be"]
#[doc = r" read, or the output cannot be rendered."]
pub(super) fn configure_family<C, R, S, E>(
    engine: &mut LocalEngine,
    connection: ConnectionId,
    configuration: C,
    apply: impl FnOnce(&mut LocalEngine, ConnectionId, C) -> Result<R, E>,
    read_status: impl FnOnce(&LocalEngine, ConnectionId) -> CliResult<S>,
    describe: impl FnOnce(&S, ConnectionId) -> Configured,
) -> CliResult<Output>
where
    R: Serialize,
    E: Into<Box<dyn Error>>,
{
    let root_revision = apply(engine, connection, configuration).map_err(Into::into)?;
    let status = read_status(engine, connection)?;
    let configured = describe(&status, connection);
    let mut value = json!({
        "schema": "clams.connection-configure.v1",
        "connection_id": connection.to_string(),
        "root_revision": serde_json::to_value(root_revision)?,
        "status": configured.status,
    });
    if let Some(object) = value.as_object_mut() {
        object.extend(
            configured
                .extras
                .into_iter()
                .map(|(key, field)| (key.to_owned(), field)),
        );
    }
    record_output(configured.message, value)
}

#[doc = r" Reads the registered connection `connection`, naming it when it does not exist."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error when the connection is absent or the root cannot be read."]
pub(super) fn require_connection(
    engine: &LocalEngine,
    connection: ConnectionId,
) -> CliResult<ConnectionDescriptor> {
    engine
        .read()?
        .connection_descriptor(connection)?
        .ok_or_else(|| format!("connection {connection} does not exist").into())
}

#[doc = r" The identity of a configured connection that has no family status of its own."]
pub(super) struct ConfiguredStatus {
    pub(super) connection_generation: clams_ledger::Generation,
    pub(super) configuration_revision: Revision,
    pub(super) data_revision: u64,
}

#[doc = r" Reads the configured revision of a connection of `kind`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error when the connection is absent, of another kind, or not configured."]
pub(super) fn read_configured_status(
    engine: &LocalEngine,
    connection: ConnectionId,
    kind: clams_storage_sqlite::api::ConnectionKind,
) -> CliResult<ConfiguredStatus> {
    let descriptor = require_connection(engine, connection)?;
    if descriptor.connection.kind != kind {
        return Err(format!("connection kind must be {} for this command", kind.as_str()).into());
    }
    let configuration = descriptor.configuration.ok_or_else(|| {
        format!(
            "{} connection has no settings; run connection configure first",
            kind.as_str()
        )
    })?;
    Ok(ConfiguredStatus {
        connection_generation: descriptor.connection.generation,
        configuration_revision: configuration.revision,
        data_revision: engine.read()?.connection_data_revision(connection)?,
    })
}

#[doc = r" The JSON status of a configured connection."]
pub(super) fn configured_status_json(status: &ConfiguredStatus) -> Value {
    json!({
        "connection_generation": status.connection_generation,
        "configuration_revision": status.configuration_revision,
        "data_revision": status.data_revision,
    })
}

#[doc = r" The file the stored kind is configured from: the NWC pairing string, else the settings JSON."]
fn input_file(args: &ConfigureArgs, kind: ConnectionKind) -> CliResult<&Path> {
    if kind == ConnectionKind::Nwc {
        return Ok(args.pairing_file.as_deref().ok_or(
            "nwc connections are configured from the wallet's pairing string; use --pairing-file FILE instead of --config",
        )?);
    }
    if args.pairing_file.is_some() {
        return Err(super::not_accepted(
            "--pairing-file",
            &[ConnectionKind::Nwc],
            kind,
        ));
    }
    Ok(args
        .config
        .as_deref()
        .ok_or("connection configure requires --config FILE")?)
}

#[doc = r" Saves the settings of the connection `args` names, read for its stored kind."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error for an unknown connection, an import-only kind, a flag the stored"]
#[doc = r" kind does not accept, or rejected settings; nothing is written on error."]
pub(super) fn run(args: &ConfigureArgs) -> CliResult<Output> {
    let mut engine =
        LocalEngine::open_or_create(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let connection = resolve_connection(&engine, &args.connection)?;
    let kind = require_connection(&engine, connection)?.connection.kind;
    let engine = &mut engine;
    let config = || input_file(args, kind);
    match kind {
        ConnectionKind::CoreLn => core_ln::configure(engine, connection, config()?),
        ConnectionKind::Lnd => lnd::configure(engine, connection, config()?),
        ConnectionKind::Nwc => nwc::configure(engine, connection, config()?),
        ConnectionKind::Phoenixd => phoenixd::configure(engine, connection, config()?),
        ConnectionKind::Address => address::configure(engine, connection, config()?),
        ConnectionKind::LiquidDescriptor => {
            liquid_descriptor::configure(engine, connection, config()?)
        }
        ConnectionKind::XPub => {
            wallet::configure(wallet::WalletKind::Xpub, engine, connection, config()?)
        }
        ConnectionKind::Descriptor => {
            wallet::configure(wallet::WalletKind::Descriptor, engine, connection, config()?)
        }
        ConnectionKind::Phoenix | ConnectionKind::Custom | ConnectionKind::River => Err(format!(
            "{0} connections are import-only and have no settings; use connection import {0}",
            kind.as_str()
        )
        .into()),
        ConnectionKind::Plugin => Err(format!(
            "plugin connections have no settings to configure; authorize them with `clams-cli connection authorize --connection {connection} --key-file <FILE>`"
        )
        .into()),
    }
}
