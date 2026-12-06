#![doc = r" Backup and restore of the data root."]

use super::{CliResult, Output, record_output};
use crate::args::storage::{BackupArgs, RestoreArgs};
use clams_engine::{BackupRequest, CancellationToken, Engine, LocalEngineFactory, RestoreRequest};
use serde_json::json;

pub(super) fn backup(args: BackupArgs, cancellation: &CancellationToken) -> CliResult<Output> {
    crate::presentation::notice("Creating a backup.")?;
    let BackupArgs {
        output: destination,
        include_credentials,
    } = args;
    let store = crate::book::open()?;
    let mut request = BackupRequest::new(destination);
    if include_credentials {
        request = request.with_credentials();
    }
    let receipt = store.backup(&request, cancellation, None)?;
    record_output(
        format!("Created backup at {}", receipt.destination.display()),
        json!({
            "schema": "clams.backup.v1",
            "status": "completed",
            "destination": receipt.destination, "root_id": receipt.root_id.to_string(),
            "data_revision": receipt.data_revision,
            "credentials_included": include_credentials,
        }),
    )
}

pub(super) fn restore(args: RestoreArgs, cancellation: &CancellationToken) -> CliResult<Output> {
    crate::presentation::notice("Restoring a backup.")?;
    let RestoreArgs { input, destination } = args;
    let factory = LocalEngineFactory::default();
    let receipt = Engine::restore(
        &RestoreRequest::new(input, destination),
        &factory,
        cancellation,
        None,
    )?;
    let quoted_root = quote_root_hint(&receipt.root.to_string_lossy());
    record_output(
        format!(
            "Restored root at {}. Published journals are retained.\nIf journals are missing or stale, run:\n  clams journals process --root {quoted_root}",
            receipt.root.display()
        ),
        json!({
            "schema": "clams.restore.v1",
            "status": "completed",
            "root": receipt.root, "root_id": receipt.root_id.to_string(),
            "data_revision": receipt.data_revision,
            "next_command": format!("clams journals process --root {quoted_root}"),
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
