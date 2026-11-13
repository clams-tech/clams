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
    let factory = LocalEngineFactory::default();
    let store = LocalEngine::open(&crate::args::data_root(), &factory)?;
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
    let processing_root = receipt.root.to_string_lossy().replace('\'', "'\\''");
    record_output(
        format!(
            "Restored root at {}. Published journals are retained.\nIf journals are missing or stale, run:\n  clams-cli journals process --root '{processing_root}'",
            receipt.root.display()
        ),
        json!({
            "schema": "clams.restore.v1",
            "root": receipt.root, "root_id": receipt.root_id,
            "data_revision": receipt.data_revision,
        }),
    )
}
