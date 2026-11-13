#![doc = "Submits transfer decisions to their atomic engine operations and presents all retained links."]

mod present;

use crate::{
    args::journals::{TransferArgs, TransferCommand},
    storage::{CliResult, Output},
    write_status::WriteStatus,
};
use clams_engine::{LocalEngine, LocalEngineFactory};
use clams_journal::decisions::{JournalLine, TransferLinkStatus};
use clams_ledger::{JournalId, LineId, Uuid};
use clams_storage_sqlite::api::transfer_links::{TransferLink, TransferLinkOutcome};

pub(super) fn run(args: TransferArgs) -> CliResult<Output> {
    let mut engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    match args.command {
        TransferCommand::List(args) => {
            let cursor = args
                .cursor
                .as_deref()
                .map(serde_json::from_str)
                .transpose()
                .map_err(crate::failure::json_context("invalid transfer link cursor"))?;
            present::list(
                &engine
                    .read()?
                    .transfer_links_page(cursor, crate::storage::page_limit(args.limit)?)?,
            )
        }
        TransferCommand::Link(args) => {
            let request = TransferLink {
                id: Uuid::new_v4(),
                from: endpoint(&args.from)?,
                to: endpoint(&args.to)?,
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

fn endpoint(values: &[String]) -> CliResult<JournalLine> {
    let [journal, line] = values else {
        return Err("an endpoint requires a journal ID and a line ID".into());
    };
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
