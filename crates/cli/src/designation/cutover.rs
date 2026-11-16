#![doc = "Saves, lists and removes cutover allocations and presents them."]

use clams_engine::{LocalEngine, LocalEngineFactory};
use clams_ledger::{DateTime, Utc};
use clams_storage_sqlite::api::cutover_allocations::CutoverAllocation;
use serde_json::{Value, json};

use crate::{
    args::designation::cutover::{CutoverCommand, RemoveCutoverArgs, SetCutoverArgs},
    storage::{CliResult, Output, record_output},
};

pub(super) fn run(command: CutoverCommand) -> CliResult<Output> {
    match command {
        CutoverCommand::Set(args) => set(&args),
        CutoverCommand::List(_) => list(),
        CutoverCommand::Remove(args) => remove(&args),
    }
}

fn instant(text: &str) -> CliResult<DateTime<Utc>> {
    Ok(
        crate::report::journal_entries::parse_bound("--effective-from", Some(text))?
            .ok_or("--effective-from needs an RFC 3339 timestamp")?,
    )
}

fn set(args: &SetCutoverArgs) -> CliResult<Output> {
    let allocation = CutoverAllocation {
        effective_from: instant(&args.effective_from)?,
        custody_id: args.custody.clone(),
        lots: args
            .lots
            .iter()
            .map(|text| super::lot(text))
            .collect::<CliResult<Vec<_>>>()?,
    };
    let mut engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let replaced = engine.set_cutover_allocation(&allocation, args.dry_run)?;
    let status = super::status(args.dry_run, replaced.as_ref() != Some(&allocation));
    record_output(
        format!(
            "Cutover allocation of custody {} at {}: {}",
            allocation.custody_id,
            allocation.effective_from.to_rfc3339(),
            status.as_str()
        ),
        status.with(json!({
            "schema": "clams.designation-cutover-set.v1",
            "allocation": allocation_json(&allocation),
            "replaced": replaced.as_ref().map(allocation_json),
        })),
    )
}

fn remove(args: &RemoveCutoverArgs) -> CliResult<Output> {
    let at = instant(&args.effective_from)?;
    crate::presentation::confirm_removal(
        args.removal,
        &format!(
            "removing the cutover allocation of custody {} at {}",
            args.custody,
            at.to_rfc3339()
        ),
    )?;
    let mut engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let removed = engine.delete_cutover_allocation(at, &args.custody, args.removal.dry_run)?;
    let status = super::status(args.removal.dry_run, removed.is_some());
    record_output(
        format!(
            "Cutover allocation of custody {} at {}: {}",
            args.custody,
            at.to_rfc3339(),
            status.as_str()
        ),
        status.with(json!({
            "schema": "clams.designation-cutover-remove.v1",
            "effective_from": at.to_rfc3339(),
            "custody_id": args.custody,
            "removed": removed.as_ref().map(allocation_json),
        })),
    )
}

fn list() -> CliResult<Output> {
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let allocations = engine.read()?.cutover_allocations()?;
    let message = if allocations.is_empty() {
        "No cutover allocations are saved".to_owned()
    } else {
        allocations
            .iter()
            .map(|allocation| {
                format!(
                    "{} {}: {}",
                    allocation.effective_from.to_rfc3339(),
                    allocation.custody_id,
                    super::lots_text(&allocation.lots)
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    record_output(
        message,
        json!({
            "schema": "clams.designation-cutover-list.v1",
            "allocations": allocations.iter().map(allocation_json).collect::<Vec<_>>(),
        }),
    )
}

fn allocation_json(allocation: &CutoverAllocation) -> Value {
    json!({
        "effective_from": allocation.effective_from.to_rfc3339(),
        "custody_id": allocation.custody_id,
        "lots": super::lots_json(&allocation.lots),
    })
}
