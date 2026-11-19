#![doc = r" Connection add: registration, optionally with settings and credentials in the same write."]

use clams_engine::connections::RegisterConnectionRequest;
use clams_ledger::{ConnectionId, Uuid};
use clams_storage_sqlite::api::ConnectionKind;
use serde_json::json;

use super::{configure, credential_files, not_accepted};
use crate::{
    args::connection::AddArgs,
    storage::{CliResult, Output, record_output},
    write_status::WriteStatus,
};

#[doc = r" Registers the connection `args` describes, configured when settings are given."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error for an unknown kind, a flag the kind does not accept, credential files"]
#[doc = r" without settings, or a rejected label, setting or credential; nothing is written on error."]
pub(super) fn run(args: AddArgs) -> CliResult<Output> {
    let kind: ConnectionKind = args.kind.parse()?;
    let plugin = match (kind, args.plugin.as_deref()) {
        (ConnectionKind::Plugin, Some(plugin)) => {
            Some(plugin.parse::<clams_journal::plugin::PluginId>()?)
        }
        (ConnectionKind::Plugin, None) => {
            return Err(
                "a plugin connection must name its plugin; add --plugin ID (see plugin list)"
                    .into(),
            );
        }
        (_, Some(_)) => return Err(not_accepted("--plugin", &[ConnectionKind::Plugin], kind)),
        (_, None) => None,
    };
    let input = args.config.as_deref().or(args.pairing_file.as_deref());
    if input.is_some() || credential_files::first(&args.credentials).is_some() {
        configure::check_flags(kind, args.pairing_file.is_some(), &args.credentials, None)?;
    }
    let input = configure::input_file(kind, args.config.as_deref(), args.pairing_file.as_deref())?;
    if input.is_none()
        && let Some(flag) = credential_files::first(&args.credentials)
    {
        return Err(format!(
            "{flag} needs the connection's settings; add --config FILE (--pairing-file FILE for nwc)"
        )
        .into());
    }
    let connection = ConnectionId::try_from(Uuid::new_v4())?;
    let mut engine = crate::book::open()?;
    let request = RegisterConnectionRequest {
        connection_id: connection,
        kind,
        label: args.label,
    };
    let Some(input) = input else {
        let root_revision = match &plugin {
            Some(plugin) => engine.register_plugin_connection(&request, plugin)?,
            None => engine.register_connection(&request)?,
        };
        return output(
            format!("Registered {} connection {}", kind.as_str(), connection),
            &request,
            plugin.as_ref(),
            root_revision,
            false,
        );
    };
    let setup = configure::setup(&engine, kind, input)?;
    let credentials = credential_files::read(&args.credentials, kind)?;
    let root_revision = engine.add_connection(&request, &setup, &credentials)?;
    let described = configure::configured(&engine, kind, connection)?;
    output(
        format!(
            "Registered {} connection {connection}. {}",
            kind.as_str(),
            described.message
        ),
        &request,
        None,
        root_revision,
        true,
    )
}

fn output(
    message: String,
    request: &RegisterConnectionRequest,
    plugin: Option<&clams_journal::plugin::PluginId>,
    root_revision: clams_ledger::Revision,
    configured: bool,
) -> CliResult<Output> {
    record_output(
        message,
        WriteStatus::Applied.with(json!({
            "schema": "clams.connection-add.v1",
            "connection_id": request.connection_id.to_string(),
            "kind": request.kind,
            "plugin": plugin.map(clams_journal::plugin::PluginId::as_str),
            "configured": configured,
            "root_revision": root_revision,
        })),
    )
}
