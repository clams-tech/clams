#![doc = r" Liquid descriptor connection configure and status."]

mod configure;
pub(super) use configure::{configured, setup};

use clams_engine::{LocalEngine, connections::LiquidDescriptorSyncStatus};
use clams_ledger::ConnectionId;

use crate::storage::CliResult;

fn read_status(
    engine: &LocalEngine,
    connection: ConnectionId,
) -> CliResult<LiquidDescriptorSyncStatus> {
    engine
        .read()?
        .liquid_descriptor_sync_status(connection)?
        .ok_or_else(|| "Liquid descriptor connection is not configured".into())
}

fn status_json(status: &LiquidDescriptorSyncStatus) -> serde_json::Value {
    serde_json::json!({
        "connection_generation": status.connection_generation,
        "configuration_revision": status.configuration_revision,
        "data_revision": status.data_revision,
        "last_sync": status.last_sync,
        "run_id": status.run_id,
        "complete": status.complete,
    })
}
