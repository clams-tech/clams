#![doc = r" Address connection update and status."]

mod configure;
pub(super) use configure::{configured, setup};

use super::configure::{ConfiguredStatus, configured_status_json, read_configured_status};
use crate::storage::CliResult;
use clams_engine::Engine;
use clams_ledger::ConnectionId;
use serde_json::Value;

fn read_status(engine: &Engine, connection: ConnectionId) -> CliResult<ConfiguredStatus> {
    read_configured_status(
        engine,
        connection,
        clams_engine::api::ConnectionKind::Address,
    )
}

fn status_json(status: &ConfiguredStatus) -> Value {
    configured_status_json(status)
}
