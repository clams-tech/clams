#![doc = "Connection commands for identity, labels, settings, sync, imports, source records and policy."]

mod address;
mod authorize;
pub(crate) mod config_file;
mod configure;
mod core_ln;
mod custom;
mod delete;
mod display;
mod get;
mod import;
mod kinds;
mod liquid_descriptor;
mod listing;
mod lnd;
mod nwc;
mod phoenix;
mod phoenixd;
mod policy;
mod records;
mod river;
pub(crate) mod selector;
mod statement;
mod sync;
mod sync_control;
mod wallet;

use std::time::{SystemTime, UNIX_EPOCH};

use clams_engine::connections::RegisterConnectionRequest;
use clams_engine::{LocalEngine, LocalEngineFactory};
use clams_ledger::{ConnectionId, Uuid};
use clams_source::Timestamp;
use clams_storage_sqlite::api::ConnectionKind;

use serde_json::json;

use crate::{
    args::connection::{AddArgs, ConnectionCommand, UpdateArgs},
    storage::{CliResult, Output, record_output},
    write_status::WriteStatus,
};

pub(crate) fn run(
    command: ConnectionCommand,
    cancellation: &clams_engine::CancellationToken,
) -> CliResult<Output> {
    match command {
        ConnectionCommand::Records(args) => records::run(&args),
        ConnectionCommand::Update(args) => update(&args),
        ConnectionCommand::Delete(args) => delete::run(&args),
        ConnectionCommand::Kinds => kinds::run(),
        ConnectionCommand::Add(args) => add(args),
        ConnectionCommand::List(args) => listing::list(args),
        ConnectionCommand::Configure(args) => configure::run(&args),
        ConnectionCommand::Authorize(args) => authorize::authorize(&args),
        ConnectionCommand::Deauthorize(args) => authorize::deauthorize(&args),
        ConnectionCommand::Sync(args) => {
            crate::presentation::notice("Syncing connections.")?;
            sync::run(&args, cancellation)
        }
        ConnectionCommand::Import(args) => import::run(args.command),
        ConnectionCommand::Get(args) => get::run(&args),
        ConnectionCommand::Policy(args) => policy::run(args),
    }
}

fn update(args: &UpdateArgs) -> CliResult<Output> {
    let mut engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let id = selector::resolve_connection(&engine, &args.connection)?;
    let changed = engine.rename_connection(id, &args.label)?;
    let message = if changed {
        format!("Updated connection {id} label to {}", args.label)
    } else {
        format!("Connection {id} already has label {}", args.label)
    };
    record_output(
        message,
        WriteStatus::committed(changed)
            .with(json!({"schema": "clams.connection-update.v1", "connection_id": id.to_string(), "label": args.label})),
    )
}

fn add(args: AddArgs) -> CliResult<Output> {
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
    let connection = ConnectionId::try_from(Uuid::new_v4())?;
    let mut engine =
        LocalEngine::open_or_create(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let request = RegisterConnectionRequest {
        connection_id: connection,
        kind,
        label: args.label,
    };
    let root_revision = match &plugin {
        Some(plugin) => engine.register_plugin_connection(&request, plugin)?,
        None => engine.register_connection(&request)?,
    };
    record_output(
        format!("Registered {} connection {}", kind.as_str(), connection),
        WriteStatus::Applied.with(json!({
            "schema": "clams.connection-add.v1",
            "connection_id": connection.to_string(),
            "kind": kind,
            "plugin": plugin.as_ref().map(clams_journal::plugin::PluginId::as_str),
            "root_revision": root_revision,
        })),
    )
}

#[doc = r" The rejection of `flag` for a `kind` connection, naming the kinds that accept it."]
pub(super) fn not_accepted(
    flag: &str,
    accepted_by: &[ConnectionKind],
    kind: ConnectionKind,
) -> Box<dyn std::error::Error> {
    let accepted = accepted_by
        .iter()
        .map(|kind| kind.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "{flag} does not apply to {} connections; it is accepted by {accepted}",
        kind.as_str()
    )
    .into()
}

fn now_millis() -> CliResult<i64> {
    Ok(i64::try_from(
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis(),
    )?)
}

pub(super) fn timestamp_now() -> CliResult<Timestamp> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?;
    Ok(Timestamp::new(
        i64::try_from(now.as_secs())?,
        now.subsec_nanos(),
    )?)
}
