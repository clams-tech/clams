#![doc = r" The confirmation, dry run and per-connection outcome of `connection sync --full`, which removes archived rows a provider no longer returns."]

use clams_engine::{
    LocalEngine, LocalEngineFactory,
    connections::{ConnectionSyncRow, ConnectionSyncSelection, FullPassOutcome},
};
use serde_json::json;

use super::flags;
use crate::{
    args::{connection::sync::SyncArgs, removal::RemovalArgs},
    presentation,
    storage::{CliResult, Output, record_output},
    write_status::WriteStatus,
};

#[doc = r" Confirms a `--full` sync, or answers its `--dry-run` without contacting any provider."]
#[doc = r""]
#[doc = r" Returns the dry-run output, or nothing when the sync should run: it is not `--full`, nothing"]
#[doc = r" would be resynced, or the removal was confirmed."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a missing connection, an import-only or unconfigured one, or a flag its kind does not"]
#[doc = r" accept, and an unavailable, declined or cancelled confirmation, before any write."]
pub(super) fn preflight(args: &SyncArgs) -> CliResult<Option<Output>> {
    if !args.full {
        return Ok(None);
    }
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let selection = match args.connection.as_deref() {
        Some(selector) => {
            let id = super::super::selector::resolve_connection(&engine, selector)?;
            let descriptor = engine
                .read()?
                .connection_descriptor(id)?
                .ok_or_else(|| format!("connection {id} does not exist"))?;
            flags::check(args, descriptor.connection.kind)?;
            ConnectionSyncSelection::One(id)
        }
        None => ConnectionSyncSelection::AllActive,
    };
    let targets = engine.syncable_connections(selection)?;
    let removal = RemovalArgs {
        dry_run: args.dry_run,
        yes: args.yes,
    };
    if !removal.dry_run {
        if !targets.is_empty() {
            presentation::confirm_removal(
                removal,
                &format!(
                    "fully resyncing {} connection(s) and removing the archived rows their providers no longer return",
                    targets.len()
                ),
            )?;
        }
        return Ok(None);
    }
    let mut message = format!(
        "Dry run: {} connection(s) would be fully resynced; nothing was written and no provider was contacted.",
        targets.len()
    );
    for target in &targets {
        message.push('\n');
        message.push_str(&target.connection.id.to_string());
        message.push(' ');
        message.push_str(target.connection.kind.as_str());
    }
    let connections = targets
        .iter()
        .map(|target| {
            json!({
                "connection_id": target.connection.id.to_string(),
                "kind": target.connection.kind.as_str(),
            })
        })
        .collect::<Vec<_>>();
    Ok(Some(record_output(
        message,
        WriteStatus::DryRun {
            would_change: !targets.is_empty(),
        }
        .with(json!({
            "schema": "clams.connection-sync-full.v1",
            "connections": connections,
        })),
    )?))
}

#[doc = r" What the engine reports a `--full` sync's pass did to the connection's archive, or nothing for a"]
#[doc = r" sync that is not `--full` or a connection skipped because it has no provider sync."]
pub(super) const fn outcome(full_pass: Option<FullPassOutcome>) -> Option<&'static str> {
    match full_pass {
        Some(FullPassOutcome::Complete) => {
            Some("full pass complete; rows the provider no longer returns were removed")
        }
        Some(FullPassOutcome::Incomplete) => Some(
            "full pass incomplete; nothing was removed and the stored cursor is unchanged, so run connection sync --full again",
        ),
        None => None,
    }
}

#[doc = r" Adds the engine's full-pass outcome to a single-connection sync's output: the JSON `full_pass`"]
#[doc = r" field (null without `--full`) and, under `--full`, the human message, or the failure when work"]
#[doc = r" after the pass failed."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns `rendered`'s own failure, prefixed with the pass outcome under `--full`."]
pub(super) fn annotate(
    full: bool,
    row: &ConnectionSyncRow,
    rendered: CliResult<Output>,
) -> CliResult<Output> {
    let described = outcome(row.full_pass).filter(|_| full);
    let mut output = match (rendered, described) {
        (Ok(output), _) => output,
        (Err(failure), Some(described)) => {
            return Err(format!("{described}; then the sync failed: {failure}").into());
        }
        (Err(failure), None) => return Err(failure),
    };
    if let Some(object) = output.value.as_object_mut() {
        object.insert("full_pass".to_owned(), json!(row.full_pass));
    }
    if let Some(described) = described.filter(|_| !presentation::plain()) {
        output.message.push('\n');
        output.message.push_str("Full resync: ");
        output.message.push_str(described);
        output.message.push('.');
    }
    Ok(output)
}
