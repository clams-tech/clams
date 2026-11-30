#![doc = r" Backup and restore of the data root."]

use super::{CliResult, Output, record_output};
use crate::args::storage::{BackupArgs, RestoreArgs};
use clams_engine::{BackupRequest, LocalEngine, LocalEngineFactory, RestoreRequest};
use serde_json::json;

pub(super) fn backup(args: BackupArgs) -> CliResult<Output> {
    crate::presentation::notice("Creating a backup.")?;
    let BackupArgs {
        output: destination,
        include_credentials,
    } = args;
    let store = crate::book::open()?;
    let receipt = store.backup(&BackupRequest {
        destination,
        include_credentials,
    })?;
    record_output(
        format!("Created backup at {}", receipt.destination.display()),
        json!({
            "schema": "clams.backup.v1",
            "destination": receipt.destination, "root_id": receipt.root_id,
            "data_revision": receipt.data_revision,
            "credentials_included": include_credentials,
        }),
    )
}

pub(super) fn restore(args: RestoreArgs) -> CliResult<Output> {
    crate::presentation::notice("Restoring a backup.")?;
    let RestoreArgs { input, destination } = args;
    let factory = LocalEngineFactory::default();
    let receipt = LocalEngine::restore(
        &RestoreRequest {
            backup: input,
            destination,
        },
        &factory,
    )?;
    let quoted_root = quote_root_hint(&receipt.root.to_string_lossy());
    record_output(
        format!(
            "Restored root at {}. Published journals are retained.\nIf journals are missing or stale, run:\n  clams journals process --root {quoted_root}",
            receipt.root.display()
        ),
        json!({
            "schema": "clams.restore.v1",
            "root": receipt.root, "root_id": receipt.root_id,
            "data_revision": receipt.data_revision,
        }),
    )
}

#[cfg(unix)]
fn quote_root_hint(root: &str) -> String {
    format!("'{}'", root.replace('\'', "'\\''"))
}

#[cfg(not(unix))]
fn quote_root_hint(root: &str) -> String {
    format!("\"{}\"", root.replace('"', "\\\""))
}
