#![doc = "Confirms connection deletion and explains how retained user decisions remain available."]

use clams_engine::{LocalEngine, LocalEngineFactory};
use clams_storage_sqlite::api::ConnectionState;
use serde_json::json;

use crate::{
    args::connection::delete::DeleteArgs,
    presentation,
    storage::{CliResult, Output, record_output},
    write_status::WriteStatus,
};

pub(super) fn run(args: &DeleteArgs) -> CliResult<Output> {
    let mut engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let id = super::selector::resolve_connection(&engine, &args.connection)?;
    presentation::confirm_removal(
        args.removal,
        &format!("deleting connection {id} and its archive"),
    )?;
    let already_deleted = engine
        .read()?
        .connection_descriptor(id)?
        .is_some_and(|descriptor| descriptor.connection.state == ConnectionState::Deleting);
    let (revision, status) = if args.removal.dry_run {
        let revision = engine.preview_connection_deletion(id)?;
        (
            revision,
            WriteStatus::DryRun {
                would_change: !already_deleted,
            },
        )
    } else {
        let revision = engine.delete_connection(id)?;
        (revision, WriteStatus::committed(!already_deleted))
    };
    let message = match (status, already_deleted) {
        (_, true) => format!("Connection {id} is already deleted; nothing changed."),
        (WriteStatus::DryRun { .. }, false) => {
            format!("Dry run: connection {id} can be deleted; nothing was written.")
        }
        (WriteStatus::Applied | WriteStatus::Unchanged, false) => format!(
            "Connection {id}: deleted. Retained user decisions are kept. Run clams-cli journals process next; use tag orphans to inspect decisions without retained events."
        ),
    };
    record_output(
        message,
        status.with(json!({
            "schema": "clams.connection-delete.v1",
            "connection_id": id.to_string(),
            "root_revision": revision,
        })),
    )
}
