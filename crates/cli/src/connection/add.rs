#![doc = "Registers one connection from its kind-specific arguments in a single write."]

mod xpub;

use clams_engine::connections::RegisterConnectionRequest;
use clams_ledger::{ConnectionId, Uuid};
use clams_storage_sqlite::api::ConnectionKind;
use serde_json::json;
use std::{fmt::Write as _, path::PathBuf};

use super::{configure, credential_files};
use crate::{
    args::connection::{
        add::{AddKind, FileArgs, Named, XpubArgs},
        credentials::CredentialArgs,
    },
    storage::{CliResult, Output, record_output},
    write_status::WriteStatus,
};

enum Input {
    File(Option<PathBuf>),
    Account(XpubArgs),
    Plugin(String),
}

fn file(kind: ConnectionKind, args: FileArgs) -> (ConnectionKind, Named, Input) {
    (kind, args.name, Input::File(args.config))
}

#[doc = "Registers the selected kind, saving any settings and credentials with the new identity."]
pub(super) fn run(args: AddKind) -> CliResult<Output> {
    let mut credentials = CredentialArgs::default();
    let (kind, name, input) = match args {
        AddKind::Address(args) => file(ConnectionKind::Address, args),
        AddKind::Descriptor(args) => file(ConnectionKind::Descriptor, args),
        AddKind::LiquidDescriptor(args) => file(ConnectionKind::LiquidDescriptor, args),
        AddKind::Xpub {
            file: args,
            account,
        } if account.xpub.is_some() => (ConnectionKind::XPub, args.name, Input::Account(account)),
        AddKind::Xpub { file: args, .. } => file(ConnectionKind::XPub, args),
        AddKind::Phoenix(name) => (ConnectionKind::Phoenix, name, Input::File(None)),
        AddKind::Custom(name) => (ConnectionKind::Custom, name, Input::File(None)),
        AddKind::River(name) => (ConnectionKind::River, name, Input::File(None)),
        AddKind::Plugin { name, plugin } => (ConnectionKind::Plugin, name, Input::Plugin(plugin)),
        AddKind::Nwc {
            name,
            pairing_file,
            ca_file,
        } => {
            credentials.ca = ca_file;
            (ConnectionKind::Nwc, name, Input::File(pairing_file))
        }
        AddKind::CoreLn {
            file: args,
            rune_file,
            ca_file,
        } => {
            credentials.rune = rune_file;
            credentials.ca = ca_file;
            file(ConnectionKind::CoreLn, args)
        }
        AddKind::Lnd {
            file: args,
            macaroon_file,
            lnc_pairing_file,
            ca_file,
        } => {
            credentials.macaroon = macaroon_file;
            credentials.lnc_pairing = lnc_pairing_file;
            credentials.ca = ca_file;
            file(ConnectionKind::Lnd, args)
        }
        AddKind::Phoenixd {
            file: args,
            password_file,
            ca_file,
        } => {
            credentials.password = password_file;
            credentials.ca = ca_file;
            file(ConnectionKind::Phoenixd, args)
        }
    };
    register(kind, name, input, &credentials)
}

fn register(
    kind: ConnectionKind,
    name: Named,
    input: Input,
    files: &CredentialArgs,
) -> CliResult<Output> {
    let connection = ConnectionId::try_from(Uuid::new_v4())?;
    let request = RegisterConnectionRequest {
        connection_id: connection,
        kind,
        label: name.label,
    };
    let mut engine = crate::book::open()?;
    let mut plugin = None;
    let setup = match input {
        Input::File(path) => path
            .as_deref()
            .map(|p| configure::setup(&engine, kind, p))
            .transpose()?,
        Input::Account(args) => Some(xpub::setup(&engine, args)?),
        Input::Plugin(id) => {
            plugin = Some(id.parse::<clams_journal::plugin::PluginId>()?);
            None
        }
    };
    let mut message = format!("Registered {} connection {connection}", kind.as_str());
    let root_revision = if let Some(settings) = &setup {
        let credentials = credential_files::read(files, kind)?;
        let revision = engine.add_connection(&request, settings, &credentials)?;
        let configured = configure::configured(&engine, kind, connection)?;
        message.push_str(". ");
        message.push_str(&configured.message);
        revision
    } else if let Some(id) = &plugin {
        engine.register_plugin_connection(&request, id)?
    } else {
        engine.register_connection(&request)?
    };
    let next = if setup.is_some() {
        format!("clams-cli connection sync --connection {connection}")
    } else if kind == ConnectionKind::Plugin {
        format!("clams-cli connection authorize --connection {connection}")
    } else if kind.has_configure_command() {
        format!("clams-cli config connection add {}", kind.as_str())
    } else {
        format!("clams-cli connection import {} --help", kind.as_str())
    };
    let mut receipt = json!({
        "schema": "clams.connection-add.v1",
        "connection_id": connection.to_string(),
        "kind": kind,
        "plugin": plugin.map(|id| id.as_str().to_owned()),
        "configured": setup.is_some(),
        "root_revision": root_revision,
        "next_command": next,
    });
    if let Some(clams_engine::connections::ConnectionSetup::XPub(settings)) = setup
        && let Some(fields) = receipt.as_object_mut()
    {
        fields.insert(
            "discovery".to_owned(),
            xpub::describe(&settings, &mut message)?,
        );
    }
    write!(message, "\nNext: {next}")?;
    record_output(message, WriteStatus::Applied.with(receipt))
}
