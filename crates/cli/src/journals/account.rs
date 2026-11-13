#![doc = "Resolves a current journal's source event and submits one posting line's account decision."]

use clams_engine::{EventAnnotationEdit, LocalEngine, LocalEngineFactory};
use clams_ledger::{JournalId, LineId};
use clams_source::EventId;
use clams_storage_sqlite::api::journal::JournalReadLimits;

use crate::{
    args::journals::JournalAccountCommand,
    event,
    storage::{CliResult, Output},
};

pub(super) fn run(command: JournalAccountCommand) -> CliResult<Output> {
    let (target, account, dry_run, schema) = match command {
        JournalAccountCommand::Set(args) => (
            args.target,
            Some(args.account),
            args.dry_run,
            "clams.journals-account-set.v1",
        ),
        JournalAccountCommand::Clear(args) => {
            crate::presentation::confirm_removal(
                args.removal,
                &format!(
                    "clearing the account decision on journal {} line {}",
                    args.target.journal, args.target.line
                ),
            )?;
            (
                args.target,
                None,
                args.removal.dry_run,
                "clams.journals-account-clear.v1",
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
            changed_at: std::time::SystemTime::now().into(),
        },
        None => EventAnnotationEdit::ClearAccount {
            journal_id,
            line_id,
        },
    };
    event::apply(
        &mut engine,
        &event_id,
        edit,
        event::write_mode(dry_run),
        schema,
    )
}

fn selected(id: &JournalId) -> CliResult<(LocalEngine, EventId)> {
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let event_id = engine
        .read()?
        .journals(JournalReadLimits::default())?
        .get(id)?
        .ok_or("journal was not found; run journals list to select an ID")?
        .metadata
        .event_id;
    Ok((engine, event_id))
}
