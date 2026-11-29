#![doc = r" Core Lightning connection update and status."]

mod configure;
pub(super) use configure::{configured, setup};
mod config;
mod import;
pub(super) use import::import;

use clams_engine::{LocalEngine, connections::CoreLnSyncStatus};
use clams_ledger::ConnectionId;
use serde_json::{Value, json};

use crate::storage::CliResult;

fn read_status(engine: &LocalEngine, connection: ConnectionId) -> CliResult<CoreLnSyncStatus> {
    engine
        .read()?
        .core_ln_sync_status(connection)?
        .ok_or_else(|| {
            "Core Lightning connection has no settings; run connection update first".into()
        })
}

fn status_json(status: &CoreLnSyncStatus) -> Value {
    json!({
        "connection_generation": status.connection_generation,
        "configuration_revision": status.configuration_revision,
        "data_revision": status.data_revision,
        "last_sync": status.last_sync,
        "channel_movement_cursor": status.channel_movement_cursor,
        "chain_movement_cursor": status.chain_movement_cursor,
        "invoice_cursor": status.invoice_cursor,
        "forward_cursor": status.forward_cursor,
        "payment_cursor": status.payment_cursor,
    })
}
