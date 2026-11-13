#![doc = r" Address connection configure and status."]

mod configure;
pub(super) use configure::configure;
mod config;

use super::configure::{ConfiguredStatus, configured_status_json, read_configured_status};
use crate::storage::CliResult;
use clams_engine::LocalEngine;
use clams_ledger::ConnectionId;
use serde_json::Value;

fn read_status(engine: &LocalEngine, connection: ConnectionId) -> CliResult<ConfiguredStatus> {
    read_configured_status(
        engine,
        connection,
        clams_storage_sqlite::api::ConnectionKind::Address,
    )
}

fn status_json(status: &ConfiguredStatus) -> Value {
    configured_status_json(status)
}
