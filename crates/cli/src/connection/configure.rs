#![doc = r" Shared configure flow for connection families: settings, credentials and output."]

use std::path::Path;

use clams_engine::{
    LocalEngine,
    connections::{ConnectionDescriptor, ConnectionSetup},
};
use clams_ledger::ConnectionId;
use clams_ledger::Revision;
use serde_json::{Value, json};

use super::{
    address, core_ln, credential_files, liquid_descriptor, lnd, nwc, phoenixd,
    selector::resolve_connection, wallet,
};
use crate::{
    args::connection::{configure::ConfigureArgs, credentials::CredentialArgs},
    storage::{CliResult, Output, record_output},
};
use clams_storage_sqlite::api::ConnectionKind;

#[doc = r" The family-specific parts of a configured-connection output."]
pub(super) struct Configured {
    pub message: String,
    pub status: Value,
    pub extras: Vec<(&'static str, Value)>,
}

#[doc = r" Renders the configured connection's status under `schema`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error when the output cannot be rendered."]
pub(super) fn render(
    schema: &str,
    connection: ConnectionId,
    root_revision: Revision,
    configured: Configured,
) -> CliResult<Output> {
    let mut value = json!({
        "schema": schema,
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
    kind: ConnectionKind,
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

#[doc = r" Rejects settings or credential flags for a kind that has none, before anything is read."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the import-only rejection, or a flag the kind does not accept."]
pub(super) fn check_flags(
    kind: ConnectionKind,
    pairing_file: bool,
    credentials: &CredentialArgs,
) -> CliResult<()> {
    match kind {
        ConnectionKind::Phoenix | ConnectionKind::River => {
            return Err(format!(
                "{0} connections are import-only and have no settings; use connection import",
                kind.as_str()
            )
            .into());
        }
        ConnectionKind::Plugin
        | ConnectionKind::Custom
        | ConnectionKind::CoreLn
        | ConnectionKind::Lnd
        | ConnectionKind::Nwc
        | ConnectionKind::Phoenixd
        | ConnectionKind::Address
        | ConnectionKind::XPub
        | ConnectionKind::Descriptor
        | ConnectionKind::LiquidDescriptor => {}
    }
    if pairing_file && kind != ConnectionKind::Nwc {
        return Err(super::not_accepted(
            "--pairing-file",
            &[ConnectionKind::Nwc],
            kind,
        ));
    }
    credential_files::check(credentials, kind)
}

#[doc = r" The settings file of the stored kind: the NWC pairing string, else the settings JSON."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects --config for nwc, which is configured from its pairing string."]
pub(super) fn input_file<'a>(
    kind: ConnectionKind,
    config: Option<&'a Path>,
    pairing_file: Option<&'a Path>,
) -> CliResult<Option<&'a Path>> {
    if kind == ConnectionKind::Nwc && config.is_some() {
        return Err("nwc connections are configured from the wallet's pairing string; use --pairing-file FILE instead of --config".into());
    }
    Ok(config.or(pairing_file))
}

#[doc = r" Reads the settings of a `kind` connection from `input`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the family's read or validation error."]
pub(super) fn setup(
    engine: &LocalEngine,
    kind: ConnectionKind,
    input: &Path,
) -> CliResult<ConnectionSetup> {
    match kind {
        ConnectionKind::CoreLn => core_ln::setup(engine, input),
        ConnectionKind::Lnd => lnd::setup(engine, input),
        ConnectionKind::Nwc => nwc::setup(input),
        ConnectionKind::Phoenixd => phoenixd::setup(input),
        ConnectionKind::Address => address::setup(engine, input),
        ConnectionKind::LiquidDescriptor => liquid_descriptor::setup(engine, input),
        ConnectionKind::XPub => wallet::setup(wallet::WalletKind::Xpub, engine, input),
        ConnectionKind::Descriptor => wallet::setup(wallet::WalletKind::Descriptor, engine, input),
        ConnectionKind::Phoenix
        | ConnectionKind::Custom
        | ConnectionKind::River
        | ConnectionKind::Plugin => {
            Err(format!("{} connections have no settings", kind.as_str()).into())
        }
    }
}

#[doc = r" Describes the configured `kind` connection."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error when its status cannot be read."]
pub(super) fn configured(
    engine: &LocalEngine,
    kind: ConnectionKind,
    connection: ConnectionId,
) -> CliResult<Configured> {
    match kind {
        ConnectionKind::CoreLn => core_ln::configured(engine, connection),
        ConnectionKind::Lnd => lnd::configured(engine, connection),
        ConnectionKind::Nwc => nwc::configured(engine, connection),
        ConnectionKind::Phoenixd => phoenixd::configured(engine, connection),
        ConnectionKind::Address => address::configured(engine, connection),
        ConnectionKind::LiquidDescriptor => liquid_descriptor::configured(engine, connection),
        ConnectionKind::XPub => wallet::configured(wallet::WalletKind::Xpub, engine, connection),
        ConnectionKind::Descriptor => {
            wallet::configured(wallet::WalletKind::Descriptor, engine, connection)
        }
        ConnectionKind::Plugin => super::plugin::configured(engine, connection),
        ConnectionKind::Custom => super::custom::settings::configured(engine, connection),
        ConnectionKind::Phoenix | ConnectionKind::River => {
            Err(format!("{} connections have no settings", kind.as_str()).into())
        }
    }
}

#[doc = r" Saves the settings, the credentials, or both of the connection `args` names."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error for an unknown connection, an import-only kind, a flag the stored"]
#[doc = r" kind does not accept, or rejected settings or credentials; nothing is written on error."]
pub(super) fn run(args: &ConfigureArgs) -> CliResult<Output> {
    let mut engine = crate::book::open()?;
    let connection = resolve_connection(&engine, &args.connection)?;
    let kind = require_connection(&engine, connection)?.connection.kind;
    if kind == ConnectionKind::Custom {
        return super::custom::settings::configure(engine, connection, args);
    }
    if args.mapping.is_given() {
        let flag = if args.mapping.mapping.is_some() {
            "--mapping"
        } else {
            "--template"
        };
        return Err(super::not_accepted(flag, &[ConnectionKind::Custom], kind));
    }
    if kind == ConnectionKind::Plugin {
        return super::plugin::configure(engine, connection, args);
    }
    if args.endpoint.is_some() || !args.options.is_empty() {
        let flag = if args.endpoint.is_some() {
            "--endpoint"
        } else {
            "--option"
        };
        return Err(super::not_accepted(flag, &[ConnectionKind::Plugin], kind));
    }
    check_flags(kind, args.pairing_file.is_some(), &args.credentials)?;
    let input = input_file(kind, args.config.as_deref(), args.pairing_file.as_deref())?;
    let settings = input.map(|input| setup(&engine, kind, input)).transpose()?;
    let credentials = credential_files::read(&args.credentials, kind)?;
    let root_revision = engine.configure_connection(connection, settings.as_ref(), &credentials)?;
    let mut described = configured(&engine, kind, connection)?;
    if settings.is_none() {
        described.message = format!(
            "Saved new credentials for {} connection {connection}; its settings are unchanged",
            kind.as_str()
        );
    }
    render(
        "clams.connection-configure.v1",
        connection,
        root_revision,
        described,
    )
}
