#![doc = r" Shared configure flow for connection families: settings, credentials and output."]

mod endpoint;

use std::path::Path;

use clams_engine::api::ConnectionKind;
use clams_engine::{
    Engine,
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
    args::connection::{credentials::CredentialArgs, update::UpdateArgs},
    storage::{CliResult, Output, record_output},
    write_status::WriteStatus,
};

#[doc = r" The family-specific parts of a configured-connection output."]
pub(super) struct Configured {
    pub message: String,
    pub status: Value,
    pub extras: Vec<(&'static str, Value)>,
}

#[doc = r" Renders the updated connection's status under `clams.connection-update.v1`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error when the output cannot be rendered."]
pub(super) fn render_update(
    connection: ConnectionId,
    label: &str,
    root_revision: Revision,
    write_status: WriteStatus,
    configured: Configured,
) -> CliResult<Output> {
    let quoted = format!("\"{}\"", label.replace('"', "\\\""));
    let mut next_command = matches!(write_status, WriteStatus::Applied)
        .then(|| format!("clams connection sync {quoted}"));
    let mut value = json!({
        "schema": "clams.connection-update.v1",
        "connection_id": connection.to_string(),
        "label": label,
        "root_revision": serde_json::to_value(root_revision)?,
        "configuration": configured.status,
    });
    if let Some(object) = value.as_object_mut() {
        for (key, field) in configured.extras {
            if key == "next_command" {
                next_command = field.as_str().map(str::to_owned);
            } else {
                object.insert(key.to_owned(), field);
            }
        }
        object.insert("next_command".to_owned(), json!(next_command));
    }
    record_output(configured.message, write_status.with(value))
}

#[doc = r" Reads the registered connection `connection`, naming it when it does not exist."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error when the connection is absent or the root cannot be read."]
pub(super) fn require_connection(
    engine: &Engine,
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
    engine: &Engine,
    connection: ConnectionId,
    kind: ConnectionKind,
) -> CliResult<ConfiguredStatus> {
    let descriptor = require_connection(engine, connection)?;
    if descriptor.connection.kind != kind {
        return Err(format!("connection kind must be {} for this command", kind.as_str()).into());
    }
    let configuration = descriptor.configuration.ok_or_else(|| {
        format!(
            "{} connection has no settings; run connection update first",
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
        ConnectionKind::CoreLn
        | ConnectionKind::Lnd
        | ConnectionKind::Nwc
        | ConnectionKind::XPub
        | ConnectionKind::Descriptor
        | ConnectionKind::Address
        | ConnectionKind::Custom
        | ConnectionKind::LiquidDescriptor
        | ConnectionKind::Phoenixd
        | ConnectionKind::Plugin
        | _ => {}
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
    engine: &Engine,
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
        _ => Err(format!("{} connections have no settings", kind.as_str()).into()),
    }
}

#[doc = r" Describes the configured `kind` connection."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error when its status cannot be read."]
pub(super) fn configured(
    engine: &Engine,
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
        _ => Err(format!("{} connections have no settings", kind.as_str()).into()),
    }
}

#[doc = r" Updates the label, settings, credentials, or any combination of the connection `args` names."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error for an unknown connection, an import-only kind with settings, a flag the"]
#[doc = r" stored kind does not accept, or rejected label, settings or credentials; nothing is written on error."]
pub(super) fn run(args: &UpdateArgs) -> CliResult<Output> {
    let mut engine = crate::book::open()?;
    let connection = resolve_connection(&engine, &args.connection)?;
    let descriptor = require_connection(&engine, connection)?;
    let kind = descriptor.connection.kind;
    let current_label = descriptor
        .configuration
        .as_ref()
        .map_or_else(String::new, |record| record.configuration.label.clone());
    if !has_config_edits(args) {
        return endpoint::update_label_only(&mut engine, connection, args);
    }
    if let Some(label) = args.label.as_deref() {
        engine.preview_rename_connection(connection, label)?;
    }
    let effective_label = args.label.as_deref().unwrap_or(&current_label).to_owned();
    endpoint::reject_kind_only_flags(kind, args)?;
    if kind == ConnectionKind::Custom {
        return super::custom::settings::update(engine, connection, &effective_label, args);
    }
    if kind == ConnectionKind::Plugin {
        return super::plugin::update(engine, connection, &effective_label, args);
    }
    if args.policy_asset.is_some() {
        return super::liquid_descriptor::update_policy_asset(
            engine,
            connection,
            &effective_label,
            args,
        );
    }
    check_flags(kind, args.pairing_file.is_some(), &args.credentials)?;
    let settings = resolve_settings(&engine, &descriptor, args)?;
    let credentials = credential_files::read(&args.credentials, kind)?;
    if args.dry_run {
        let root_revision =
            engine.preview_connection_configuration(connection, settings.as_ref(), &credentials)?;
        return render_update(
            connection,
            &effective_label,
            root_revision,
            WriteStatus::DryRun { would_change: true },
            Configured {
                message: format!(
                    "Dry run: proposed update for {} connection {effective_label} is valid; nothing was written",
                    kind.as_str()
                ),
                status: Value::Null,
                extras: Vec::new(),
            },
        );
    }
    let had_credentials = endpoint::has_saved_credentials(&engine, connection, kind)?;
    let mut root_revision =
        engine.configure_connection(connection, settings.as_ref(), &credentials)?;
    if let Some(label) = args.label.as_deref()
        && engine.rename_connection(connection, label)?
    {
        root_revision = engine.read()?.root_info()?.data_revision;
    }
    let has_credentials_now = endpoint::has_saved_credentials(&engine, connection, kind)?;
    let credentials_cleared = had_credentials && !has_credentials_now;
    let mut described = configured(&engine, kind, connection)?;
    if settings.is_none() {
        described.message = format!(
            "Saved new credentials for {} connection {effective_label}; its settings are unchanged",
            kind.as_str()
        );
    }
    if credentials_cleared {
        let cred_next = endpoint::credential_next_command(kind, &effective_label);
        described.message = format!(
            "{}\nWarning: saved credentials were cleared because settings changed incompatibly; supply credentials with `{cred_next}`.",
            described.message
        );
        described.extras.push(("credentials_cleared", json!(true)));
        described.extras.push(("next_command", json!(cred_next)));
    }
    render_update(
        connection,
        &effective_label,
        root_revision,
        WriteStatus::Applied,
        described,
    )
}

fn resolve_settings(
    engine: &Engine,
    descriptor: &ConnectionDescriptor,
    args: &UpdateArgs,
) -> CliResult<Option<ConnectionSetup>> {
    if let Some(url) = args.endpoint.as_deref() {
        return Ok(Some(endpoint::replace_endpoint(descriptor, url)?));
    }
    if !args.script_type.is_empty() || args.xpub_file.is_some() {
        return Ok(Some(wallet::update_xpub(
            descriptor,
            &args.script_type,
            args.xpub_file.as_deref(),
        )?));
    }
    let kind = descriptor.connection.kind;
    let input = input_file(kind, args.config.as_deref(), args.pairing_file.as_deref())?;
    input.map(|input| setup(engine, kind, input)).transpose()
}

fn has_config_edits(args: &UpdateArgs) -> bool {
    args.config.is_some()
        || args.pairing_file.is_some()
        || args.endpoint.is_some()
        || !args.options.is_empty()
        || args.mapping.is_given()
        || args.credentials.rune.is_some()
        || args.credentials.macaroon.is_some()
        || args.credentials.lnc_pairing.is_some()
        || args.credentials.password.is_some()
        || args.credentials.ca.is_some()
        || args.policy_asset.is_some()
        || !args.script_type.is_empty()
        || args.xpub_file.is_some()
}
