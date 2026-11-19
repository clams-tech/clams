#![doc = r" LND connection configure and status."]

mod configure;
pub(super) use configure::{configured, setup};
mod config;

use clams_engine::{LocalEngine, connections::LndSyncStatus};
use clams_ledger::ConnectionId;
use serde_json::{Value, json};

use crate::storage::CliResult;

fn read_status(engine: &LocalEngine, connection: ConnectionId) -> CliResult<LndSyncStatus> {
    engine
        .read()?
        .lnd_sync_status(connection)?
        .ok_or_else(|| "LND connection has no settings; run connection configure first".into())
}

fn status_json(status: &LndSyncStatus) -> Value {
    json!({
        "connection_generation": status.connection_generation,
        "configuration_revision": status.configuration_revision,
        "data_revision": status.data_revision,
        "last_sync": status.last_sync,
        "invoice_offset": status.invoice_offset,
        "payment_offset": status.payment_offset,
        "forward_cursor": status.forward_cursor,
        "profile": status.profile,
        "transaction_start_height": status.profile.transaction_start_height(),
        "transaction_end_height": Value::Null,
    })
}

const fn transport_name(
    transport: clams_storage_sqlite::api::catalogue::LndTransport,
) -> &'static str {
    match transport {
        clams_storage_sqlite::api::catalogue::LndTransport::Rest => "REST",
        clams_storage_sqlite::api::catalogue::LndTransport::Grpc => "gRPC",
        clams_storage_sqlite::api::catalogue::LndTransport::Lnc => "LNC",
    }
}
