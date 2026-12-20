#![doc = "Registers one connection from its kind-specific arguments in a single write."]

mod bitcoin;
mod lightning;
mod liquid;
pub(super) mod xpub;

use clams_engine::api::ConnectionKind;
use clams_engine::{
    Engine,
    connections::{ConnectionSetup, PluginSetup, RegisterConnectionRequest},
};
use clams_journal::plugin::PluginId;
use clams_ledger::ConnectionId;
use serde_json::json;
use std::{fmt::Write as _, path::PathBuf};

use super::{configure, credential_files};
use crate::{
    args::connection::{
        add::{AddKind, FileArgs, Named, PluginArgs, XpubArgs},
        credentials::CredentialArgs,
    },
    storage::{CliResult, Output, record_output},
    write_status::WriteStatus,
};

enum Input {
    Settings(ConnectionSetup),
    Node(lightning::PendingNode),
    Addresses(crate::args::connection::add::bitcoin::AddressArgs),
    Descriptors(crate::args::connection::add::bitcoin::DescriptorArgs),
    Liquid(crate::args::connection::add::liquid::MemberArgs),
    File(Option<PathBuf>),
    Account(XpubArgs),
    Plugin(PluginArgs),
    Mapping(crate::args::connection::custom::MappingArgs),
}

fn file(kind: ConnectionKind, args: FileArgs) -> (ConnectionKind, Named, Input) {
    (kind, args.name, Input::File(args.config))
}

#[doc = "Registers the selected kind, saving any settings and credentials with the new identity."]
pub(super) fn run(args: AddKind) -> CliResult<Output> {
    let mut credentials = CredentialArgs::default();
    let (kind, name, input) = match args {
        AddKind::Address { file, wallet } => bitcoin::address_input(file, wallet),
        AddKind::Descriptor { file, wallet } => bitcoin::descriptor_input(file, wallet),
        AddKind::LiquidDescriptor {
            file: args,
            members,
        } => (
            ConnectionKind::LiquidDescriptor,
            args.name,
            if members.descriptor_file.is_empty() {
                Input::File(args.config)
            } else {
                Input::Liquid(members)
            },
        ),
        AddKind::Xpub {
            file: args,
            account,
        } if account.xpub_file.is_some() => {
            (ConnectionKind::XPub, args.name, Input::Account(account))
        }
        AddKind::Xpub { file: args, .. } => file(ConnectionKind::XPub, args),
        AddKind::Phoenix(name) => (ConnectionKind::Phoenix, name, Input::File(None)),
        AddKind::Custom { name, mapping } => {
            (ConnectionKind::Custom, name, Input::Mapping(mapping))
        }
        AddKind::River(name) => (ConnectionKind::River, name, Input::File(None)),
        AddKind::Plugin { name, plugin } => {
            credentials.ca.clone_from(&plugin.ca_file);
            (ConnectionKind::Plugin, name, Input::Plugin(plugin))
        }
        AddKind::Nwc {
            name,
            pairing_file,
            ca_file,
        } => {
            credentials.ca = ca_file;
            (ConnectionKind::Nwc, name, Input::File(Some(pairing_file)))
        }
        AddKind::CoreLn {
            node,
            endpoint,
            transport,
            source,
            rune_file,
            ca_file,
        } => {
            credentials.rune = rune_file;
            credentials.ca = ca_file;
            lightning::registration(
                node,
                endpoint,
                lightning::Service::CoreLn(transport, source),
            )?
        }
        AddKind::Lnd {
            node,
            endpoint,
            transport,
            source,
            macaroon_file,
            lnc_pairing_file,
            ca_file,
        } => {
            credentials.macaroon = macaroon_file;
            credentials.lnc_pairing = lnc_pairing_file;
            credentials.ca = ca_file;
            lnd_registration(node, endpoint, transport, source, &credentials)?
        }
        AddKind::Phoenixd {
            node,
            endpoint,
            history_from_millis,
            password_file,
            ca_file,
        } => {
            credentials.password = password_file;
            credentials.ca = ca_file;
            lightning::registration(
                node,
                endpoint,
                lightning::Service::Phoenixd(history_from_millis),
            )?
        }
    };
    register(kind, name, input, &credentials)
}

fn lnd_registration(
    node: crate::args::connection::add::lightning::NodeArgs,
    endpoint: Option<String>,
    transport: Option<crate::args::connection::add::lightning::LndApi>,
    source: Option<String>,
    credentials: &CredentialArgs,
) -> CliResult<(ConnectionKind, Named, Input)> {
    use crate::args::connection::add::lightning::LndApi;
    let effective = if transport.is_none() && credentials.lnc_pairing.is_some() {
        Some(LndApi::Lnc)
    } else {
        transport
    };
    if endpoint.is_some() {
        match effective.unwrap_or(LndApi::Grpc) {
            LndApi::Lnc if credentials.lnc_pairing.is_none() => {
                return Err(
                    "supply --lnc-pairing-file with --transport lnc (run `clams config connection add lnd --input lnc-pairing` for fields)"
                        .into(),
                );
            }
            LndApi::Grpc | LndApi::Rest if credentials.macaroon.is_none() => {
                return Err(
                    "supply --macaroon-file with --endpoint for gRPC/REST (or pass --transport lnc --lnc-pairing-file FILE for LNC)"
                        .into(),
                );
            }
            LndApi::Grpc | LndApi::Rest | LndApi::Lnc => {}
        }
    }
    lightning::registration(node, endpoint, lightning::Service::Lnd(effective, source))
}

enum Registration {
    Configured(ConnectionSetup),
    Plugin {
        id: PluginId,
        setup: PluginSetup,
        authorize: bool,
        credential_file: Option<PathBuf>,
        no_open_browser: bool,
        timeout_seconds: u64,
    },
    Unconfigured,
}

impl Input {
    fn resolve(
        self,
        engine: &Engine,
        kind: ConnectionKind,
        files: &CredentialArgs,
    ) -> CliResult<Registration> {
        let setup = match self {
            Self::Settings(settings) => settings,
            Self::Node(node) => node.setup(engine)?,
            Self::Addresses(args) => bitcoin::addresses(engine, args)?,
            Self::Descriptors(args) => bitcoin::descriptors(engine, args)?,
            Self::Liquid(members) => liquid::setup(engine, members)?,
            Self::File(Some(path)) => configure::setup(engine, kind, &path)?,
            Self::Account(args) => xpub::setup(engine, args)?,
            Self::Mapping(args) => super::custom::settings::setup(&args)?,
            Self::Plugin(onboarding) => {
                return Ok(Registration::Plugin {
                    id: onboarding.plugin.parse()?,
                    setup: PluginSetup::new()
                        .with_endpoint(onboarding.endpoint)
                        .with_options(onboarding.options)
                        .with_ca(credential_files::read(files, kind)?.ca),
                    authorize: onboarding.authorize,
                    credential_file: onboarding.credential_file,
                    no_open_browser: onboarding.no_open_browser,
                    timeout_seconds: onboarding.timeout_seconds.unwrap_or(
                        crate::args::browser_auth::BrowserAuthArgs::DEFAULT_TIMEOUT_SECONDS,
                    ),
                });
            }
            Self::File(None) => return Ok(Registration::Unconfigured),
        };
        Ok(Registration::Configured(setup))
    }
}

fn register(
    kind: ConnectionKind,
    name: Named,
    input: Input,
    files: &CredentialArgs,
) -> CliResult<Output> {
    let connection = ConnectionId::try_from(uuid::Uuid::new_v4().into_bytes())?;
    let request = RegisterConnectionRequest::new(connection, kind, name.label);
    let mut engine = crate::book::open()?;
    let registration = input.resolve(&engine, kind, files)?;
    let configured = matches!(registration, Registration::Configured(_));
    let mut message = format!("Registered {} connection {connection}", kind.as_str());
    let mut discovery = None;
    let mut plugin = None;
    let (root_revision, next) = match registration {
        Registration::Configured(settings) => {
            discovery = bitcoin::describe(&settings, &mut message)?;
            let credentials = credential_files::read(files, kind)?;
            let revision = engine
                .add_connection(&request, &settings, &credentials)
                .map_err(super::custom::settings::setup_error)?;
            let next = if let Some(flag) = lightning::missing_auth(&settings, files) {
                message.push_str("\nSettings saved. Supply the node credential before syncing.");
                format!("clams connection update {connection} {flag} FILE")
            } else if kind == ConnectionKind::Custom {
                let status = configure::configured(&engine, kind, connection)?;
                write!(message, "\n{}", status.message)?;
                format!("clams connection import {connection} FILE")
            } else {
                let status = configure::configured(&engine, kind, connection)?;
                write!(message, "\n{}", status.message)?;
                format!("clams connection sync {connection}")
            };
            (revision, next)
        }
        Registration::Plugin {
            id,
            setup,
            authorize,
            credential_file,
            no_open_browser,
            timeout_seconds,
        } => {
            let plugins_dir = crate::args::plugins_dir();
            let revision = engine.add_plugin_connection(&request, &plugins_dir, &id, &setup)?;
            let installed = clams_engine::plugins::installed_plugin(&plugins_dir, &id)?
                .ok_or_else(|| clams_engine::plugins::PluginStoreError::NotInstalled {
                    plugin: id.clone(),
                })?;
            let manifest = installed.manifest();
            let next = if authorize || credential_file.is_some() {
                super::authorize::run_immediate_authorization(
                    &mut engine,
                    connection,
                    credential_file.as_deref(),
                    no_open_browser,
                    timeout_seconds,
                )?;
                message.push_str("\nConnection authorized.");
                format!("clams connection sync {connection}")
            } else {
                plugin_next_command(&plugins_dir, manifest, connection)
            };
            plugin = Some(id);
            (revision, next)
        }
        Registration::Unconfigured => register_unconfigured(&mut engine, &request)?,
    };
    let mut receipt = json!({
        "schema": "clams.connection-add.v1",
        "connection_id": connection.to_string(),
        "kind": kind,
        "plugin": plugin.as_ref().map(PluginId::as_str),
        "configured": configured,
        "root_revision": root_revision,
        "next_command": next,
    });
    if let (Some(discovery), Some(fields)) = (discovery, receipt.as_object_mut()) {
        fields.insert("discovery".to_owned(), discovery);
    }
    write!(message, "\nNext: {next}")?;
    record_output(message, WriteStatus::Applied.with(receipt))
}

fn plugin_next_command(
    plugins_dir: &std::path::Path,
    manifest: &clams_engine::plugins::Manifest,
    connection: ConnectionId,
) -> String {
    if matches!(
        clams_engine::plugins::required_license(plugins_dir, manifest, None),
        Err(clams_engine::plugins::PluginStoreError::LicenseRequired { .. })
    ) {
        return format!(
            "clams plugin license fetch {} --key-file FILE",
            manifest.id()
        );
    }
    if manifest.credential_file() {
        format!("clams connection authorize {connection} --credential-file FILE")
    } else {
        format!("clams connection authorize {connection}")
    }
}

#[doc = "Registers a connection without settings, a River one with the book's USD asset, and names"]
#[doc = "the command that comes next."]
fn register_unconfigured(
    engine: &mut Engine,
    request: &RegisterConnectionRequest,
) -> CliResult<(clams_ledger::Revision, String)> {
    let kind = request.kind;
    if kind == ConnectionKind::River {
        let next = format!("clams connection import {} FILE", request.connection_id);
        return Ok((engine.add_river_connection(request)?, next));
    }
    let next = if matches!(kind, ConnectionKind::Lnd | ConnectionKind::CoreLn) {
        format!(
            "clams connection import {} FILE --dataset DATASET",
            request.connection_id
        )
    } else if kind.has_configure_command() {
        format!("clams config connection add {}", kind.as_str())
    } else {
        "clams connection import --help".to_owned()
    };
    Ok((engine.register_connection(request)?, next))
}
