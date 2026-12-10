#![doc = "Connection commands for identity, labels, settings, sync, imports, source records and policy."]

mod add;
mod address;
pub(crate) mod authorize;
pub(crate) mod config_file;
mod configure;
mod core_ln;
mod credential_files;
pub(crate) mod custom;
mod delete;
pub(crate) mod display;
mod get;
mod import;
mod imports;
mod liquid_descriptor;
mod listing;
mod lnd;
mod nwc;
mod phoenix;
mod phoenixd;
mod plugin;
mod policy;
mod records;
mod river;
pub(crate) mod scan_scope;
pub(crate) mod selector;
mod statement;
mod sync;
mod sync_control;
mod wallet;

use std::time::{SystemTime, UNIX_EPOCH};

use clams_engine::api::ConnectionKind;
use clams_source::Timestamp;

use crate::{
    args::connection::ConnectionCommand,
    storage::{CliResult, Output},
};

pub(crate) fn run(
    command: ConnectionCommand,
    cancellation: &clams_engine::CancellationToken,
) -> CliResult<Output> {
    match command {
        ConnectionCommand::Records(args) => records::run(&args),
        ConnectionCommand::Update(args) => configure::run(&args),
        ConnectionCommand::Delete(args) => delete::run(&args),
        ConnectionCommand::Add(args) => add::run(args),
        ConnectionCommand::List(args) => listing::list(&args),
        ConnectionCommand::Authorize(args) => authorize::authorize(&args),
        ConnectionCommand::Deauthorize(args) => authorize::deauthorize(&args),
        ConnectionCommand::Sync(args) => {
            crate::presentation::notice("Syncing connections.")?;
            sync::run(&args, cancellation)
        }
        ConnectionCommand::Import(args) => import::run(&args),
        ConnectionCommand::Imports(args) => imports::run(&args),
        ConnectionCommand::Get(args) => get::run(&args),
        ConnectionCommand::Policy(args) => policy::run(args),
    }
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
