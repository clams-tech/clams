#![doc = r" NWC connection configure from the wallet's pairing string, and status."]

use clams_engine::{
    LocalEngine,
    connections::{
        ConfigureNwcConnectionRequest, NwcSyncStatus, runtime_material::MAX_NWC_PAIRING_FILE_BYTES,
    },
};
use clams_ledger::ConnectionId;
use serde_json::{Value, json};
use std::path::Path;

use super::configure::{Configured, configure_family};
use crate::storage::{CliResult, Output};

pub(super) fn configure(
    engine: &mut LocalEngine,
    connection: ConnectionId,
    pairing_file: &Path,
) -> CliResult<Output> {
    let bytes = super::config_file::read_bytes(
        pairing_file,
        "NWC pairing file",
        MAX_NWC_PAIRING_FILE_BYTES,
    )?;
    let pairing = String::from_utf8(bytes).map_err(crate::failure::context(
        "NWC pairing file must be UTF-8 text; copy the pairing string again",
    ))?;
    configure_family(
        engine,
        connection,
        pairing,
        |engine, connection, pairing| {
            engine.configure_nwc_connection(&ConfigureNwcConnectionRequest {
                connection_id: connection,
                pairing,
            })
        },
        read_status,
        |status, connection| Configured {
            message: format!(
                "Configured NWC connection {} at revision {}; the pairing secret is saved and sync records the wallet's network",
                connection, status.configuration_revision.0,
            ),
            status: status_json(status),
            extras: Vec::new(),
        },
    )
}

fn read_status(engine: &LocalEngine, connection: ConnectionId) -> CliResult<NwcSyncStatus> {
    engine
        .read()?
        .nwc_sync_status(connection)?
        .ok_or_else(|| "NWC connection has no settings; run connection configure first".into())
}

fn status_json(status: &NwcSyncStatus) -> Value {
    json!(status)
}
