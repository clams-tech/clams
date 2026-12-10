#![doc = "Submits transfer decisions to their atomic engine operations and presents all retained links."]

mod present;
mod suggest;

use crate::{
    args::journals::{TransferArgs, TransferCommand},
    storage::{CliResult, Output},
    write_status::WriteStatus,
};
use clams_engine::WriteMode;
use clams_engine::api::TransferLinkId;
use clams_engine::api::transfer_links::{TransferLink, TransferLinkFilter, TransferLinkOutcome};
use clams_journal::decisions::{JournalLine, TransferLinkStatus};
use clams_ledger::{JournalId, LineId};

pub(super) fn run(args: TransferArgs) -> CliResult<Output> {
    let mut engine = crate::book::open()?;
    match args.command {
        TransferCommand::List(args) => {
            let cursor = crate::presentation::decode_optional_cursor(
                args.cursor.as_deref(),
                "transfer link",
            )?;
            let filter = if args.inactive {
                TransferLinkFilter::InactiveOnly
            } else {
                TransferLinkFilter::All
            };
            present::list(&engine.read()?.transfer_links_page_filtered(
                filter,
                cursor,
                crate::storage::page_limit(args.limit)?,
            )?)
        }
        TransferCommand::Suggest(args) => suggest::run(&engine, &args),
        TransferCommand::Link(args) => {
            let request = TransferLink {
                id: TransferLinkId::try_from(uuid::Uuid::new_v4().into_bytes())?,
                from: endpoint(&args.from_journal, &args.from_line)?,
                to: endpoint(&args.to_journal, &args.to_line)?,
                asserted_at: crate::display::now_timestamp(),
            };
            let (outcome, eligibility) =
                engine.link_transfer(&request, write_mode(args.dry_run))?;
            mutation("link", args.dry_run, outcome, Some(eligibility))
        }
        TransferCommand::Delete(args) => {
            crate::presentation::confirm_removal(
                args.removal,
                &format!("deleting transfer link {}", args.link),
            )?;
            let outcome =
                engine.delete_transfer_link(args.link, write_mode(args.removal.dry_run))?;
            mutation("delete", args.removal.dry_run, outcome, None)
        }
    }
}

const fn write_mode(dry_run: bool) -> WriteMode {
    if dry_run {
        WriteMode::DryRun
    } else {
        WriteMode::Apply
    }
}

fn endpoint(journal: &str, line: &str) -> CliResult<JournalLine> {
    Ok(JournalLine {
        journal_id: JournalId::new(journal)?,
        line_id: LineId::new(line)?,
    })
}

fn mutation(
    action: &str,
    dry_run: bool,
    outcome: TransferLinkOutcome,
    eligibility: Option<TransferLinkStatus>,
) -> CliResult<Output> {
    let (changed, link) = match outcome {
        TransferLinkOutcome::Changed(link) => (true, Some(link)),
        TransferLinkOutcome::Unchanged(link) => (false, link),
        _ => (false, None),
    };
    let status = if dry_run {
        WriteStatus::DryRun {
            would_change: changed,
        }
    } else {
        WriteStatus::committed(changed)
    };
    present::mutation(action, status, link.as_ref(), eligibility)
}
