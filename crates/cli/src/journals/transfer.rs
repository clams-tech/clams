#![doc = "Submits transfer decisions to their atomic engine operations and presents all retained links."]

mod present;

use crate::{
    args::journals::{TransferArgs, TransferCommand},
    storage::{CliResult, Output},
    write_status::WriteStatus,
};
use clams_journal::decisions::{JournalLine, TransferLinkStatus};
use clams_ledger::{JournalId, LineId, Uuid};
use clams_storage_sqlite::api::transfer_links::{
    TransferLink, TransferLinkFilter, TransferLinkOutcome,
};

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
        TransferCommand::Link(args) => {
            let request = TransferLink {
                id: Uuid::new_v4(),
                from: endpoint(&args.from_journal, &args.from_line)?,
                to: endpoint(&args.to_journal, &args.to_line)?,
                asserted_at: std::time::SystemTime::now().into(),
            };
            let (outcome, eligibility) = engine.link_transfer(&request, args.dry_run)?;
            mutation("link", args.dry_run, outcome, Some(eligibility))
        }
        TransferCommand::Delete(args) => {
            crate::presentation::confirm_removal(
                args.removal,
                &format!("deleting transfer link {}", args.link),
            )?;
            let outcome = engine.delete_transfer_link(args.link, args.removal.dry_run)?;
            mutation("delete", args.removal.dry_run, outcome, None)
        }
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
