#![doc = r" LND connection update and status."]

mod configure;
pub(super) use configure::{configured, setup};
mod config;
mod import;
pub(super) use import::import;

use clams_engine::api::catalogue::LndTransport;
use clams_engine::{Engine, connections::LndSyncStatus};
use clams_ledger::ConnectionId;
use serde_json::{Value, json};

use crate::storage::CliResult;

fn read_status(engine: &Engine, connection: ConnectionId) -> CliResult<LndSyncStatus> {
    engine
        .read()?
        .lnd_sync_status(connection)?
        .ok_or_else(|| "LND connection has no settings; run connection update first".into())
}

pub(super) fn status_json(status: &LndSyncStatus) -> Value {
    json!({
        "connection_generation": status.connection_generation,
        "configuration_revision": status.configuration_revision,
        "data_revision": status.data_revision,
        "last_sync": status.last_sync.map(crate::display::source_rfc3339),
        "invoice_offset": status.invoice_offset,
        "payment_offset": status.payment_offset,
        "forward_cursor": status.forward_cursor,
    })
}

const fn transport_name(transport: LndTransport) -> &'static str {
    match transport {
        LndTransport::Rest => "REST",
        LndTransport::Grpc => "gRPC",
        LndTransport::Lnc => "LNC",
        _ => "unknown",
    }
}
