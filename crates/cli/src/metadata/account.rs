#![doc = "Resolves live journal source events and submits single-line or bulk posting-line account remaps."]

mod remap;

use clams_engine::api::journal::JournalReadLimits;
use clams_engine::{Engine, EventAnnotationEdit};
use clams_ledger::{JournalId, LineId};
use clams_source::EventId;

use super::edit::{apply_edits_with_warnings, write_mode};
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
    let line_id = LineId::new(&target.line)?;
    let (mut engine, journal_id, event_id, source_account_id) =
        selected(&target.journal, &line_id)?;
    let mut warnings = Vec::new();
    let edit = match account {
        Some(selector) => {
            let read = engine.read()?;
            let target_id = read.account_by_selector(&selector)?.definition.id;
            if let Some(source_id) = source_account_id
                && let Some(warning) = read.account_remap_warning(source_id, target_id)?
            {
                warnings.push(warning);
            }
            EventAnnotationEdit::SetAccount {
                journal_id,
                line_id,
                account_id: target_id,
                changed_at: crate::display::now_timestamp(),
            }
        }
        None => EventAnnotationEdit::ClearAccount {
            journal_id,
            line_id,
        },
    };
    apply_edits_with_warnings(
        &mut engine,
        &event_id,
        vec![edit],
        write_mode(dry_run),
        schema,
        &warnings,
    )
}

fn selected(
    raw: &str,
    line_id: &LineId,
) -> CliResult<(Engine, JournalId, EventId, Option<clams_ledger::AccountId>)> {
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let id = super::resolve::journal_id(&read, raw, None)?;
    let event = read
        .journals(JournalReadLimits::default())?
        .get(&id)?
        .ok_or(
            "journal was not found; run journals list to select an ID, or use `clams metadata clear <EVENT_ID> --account <JOURNAL_ID>=<LINE_ID>` for orphaned records",
        )?;
    let effective = clams_engine::adjusted_journal(&event)?;
    let source_account_id = effective
        .postings()
        .iter()
        .find(|posting| posting.line_id() == line_id)
        .map(clams_ledger::Posting::account_id);
    drop(read);
    Ok((engine, id, event.metadata.event_id, source_account_id))
}
