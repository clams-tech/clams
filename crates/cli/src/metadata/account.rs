#![doc = "Resolves live journal source events and submits single-line or bulk posting-line account remaps."]

mod remap;

use clams_engine::api::journal::JournalReadLimits;
use clams_engine::{Engine, EventAnnotationEdit};
use clams_ledger::{JournalId, LineId};
use clams_source::EventId;

use super::edit::{apply_edits, write_mode};
use crate::args::metadata::account::AccountCommand;
use crate::storage::{CliResult, Output};

pub(super) fn run(command: AccountCommand) -> CliResult<Output> {
    let (target, account, dry_run, schema) = match command {
        AccountCommand::Remap(args) => return remap::run(&args),
        AccountCommand::Set(args) => (
            args.target,
            Some(args.account),
            args.dry_run,
            "clams.metadata-account-set.v1",
        ),
        AccountCommand::Clear(args) => {
            crate::presentation::confirm_removal(
                args.removal,
                &format!(
                    "clearing the account remap on journal {} line {}",
                    args.target.journal, args.target.line
                ),
            )?;
            (
                args.target,
                None,
                args.removal.dry_run,
                "clams.metadata-account-clear.v1",
            )
        }
    };
    let journal_id = JournalId::new(&target.journal)?;
    let line_id = LineId::new(&target.line)?;
    let (mut engine, event_id) = selected(&journal_id)?;
    let edit = match account {
        Some(selector) => EventAnnotationEdit::SetAccount {
            journal_id,
            line_id,
            account_id: engine.read()?.account_by_selector(&selector)?.definition.id,
            changed_at: crate::display::now_timestamp(),
        },
        None => EventAnnotationEdit::ClearAccount {
            journal_id,
            line_id,
        },
    };
    apply_edits(
        &mut engine,
        &event_id,
        vec![edit],
        write_mode(dry_run),
        schema,
    )
}

fn selected(id: &JournalId) -> CliResult<(Engine, EventId)> {
    let engine = crate::book::open()?;
    let event_id = engine
        .read()?
        .journals(JournalReadLimits::default())?
        .get(id)?
        .ok_or(
            "journal was not found; run journals list to select an ID, or use `clams metadata clear <EVENT_ID> --account <JOURNAL_ID>=<LINE_ID>` for orphaned records",
        )?
        .metadata
        .event_id;
    Ok((engine, event_id))
}
