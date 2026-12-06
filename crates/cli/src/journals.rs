#![doc = "Publishes journals and dispatches journal browsing, counts and accounting issues."]

mod issues;
pub(crate) use issues::{report_json as issue_report_json, report_reason as issue_report_reason};
mod read;
pub(crate) use read::{
    LabelCache, journal_net_amounts, net_display_cell, net_to_json, selection,
    selection_with_account,
};
mod transfer;

use clams_engine::{
    CancellationToken, JournalSource, JournalSourceOutcome, JournalSourceStatus,
    ProcessJournalsRequest, ProcessPublicationStatus,
};
use serde_json::json;
use std::fmt::Write as _;

use crate::{
    args::journals::{JournalsCommand, ProcessArgs},
    presentation,
    storage::{CliResult, Output, record_output},
    table,
};

pub(crate) fn run(command: JournalsCommand) -> CliResult<Output> {
    match command {
        JournalsCommand::Transfer(args) => transfer::run(args),
        JournalsCommand::List(args) if args.count => read::count(&args),
        JournalsCommand::List(args) => read::list(&args),
        JournalsCommand::Get(args) => read::get(&args),
        JournalsCommand::Process(args) => process(&args),
        JournalsCommand::Issues(args) => issues::run(&args),
    }
}

fn process(args: &ProcessArgs) -> CliResult<Output> {
    presentation::notice("Processing journals.")?;
    let mut engine = crate::book::open()?;
    let receipt = engine.process_journals(
        &ProcessJournalsRequest::new(args.full),
        &CancellationToken::default(),
        None,
    )?;
    let publication = match receipt.publication {
        ProcessPublicationStatus::Unchanged => "unchanged",
        ProcessPublicationStatus::Published | _ => "published",
    };
    let read = engine.read()?;
    let sources = receipt
        .sources
        .iter()
        .map(|outcome| {
            let connection_label = outcome
                .connection_id
                .map(|id| crate::connection::selector::label(&read, id))
                .transpose()?;
            Ok(json!({
                "source": outcome.source,
                "connection_id": outcome.connection_id.map(|id| id.to_string()),
                "connection_label": connection_label,
                "status": outcome.status,
                "record_count": outcome.record_count,
                "journal_count": outcome.journal_count,
                "issue_count": outcome.issue_count,
                "coverage": outcome.coverage,
            }))
        })
        .collect::<CliResult<Vec<_>>>()?;
    let generation = receipt.published.generation.0;
    let journal_count = receipt.published.journal_count;
    let issue_count = receipt.published.issue_count;
    let mut message = match receipt.publication {
        ProcessPublicationStatus::Unchanged => format!(
            "Journal generation {generation} was already current with {journal_count} journal(s)",
        ),
        ProcessPublicationStatus::Published | _ => format!(
            "Processed {} source(s) into journal generation {generation} with {journal_count} journal(s)",
            receipt.processed_source_count(),
        ),
    };
    let unfinished_sync_count = receipt.unfinished_sync_count();
    write!(message, "; {issue_count} issue(s)")?;
    if unfinished_sync_count != 0 {
        write!(
            message,
            "; {unfinished_sync_count} source(s) need evidence (unfinished sync)"
        )?;
    }
    message.push_str("\n\n");
    let orphaned_metadata_count = read.event_metadata_counts()?.orphaned;
    message.push_str(&table::render(
        &["Source", "Connection", "Status", "Journals", "Issues"],
        &receipt
            .sources
            .iter()
            .map(|outcome| human_row(&read, outcome))
            .collect::<CliResult<Vec<_>>>()?,
    ));
    if orphaned_metadata_count > 0 {
        write!(
            message,
            "\nOrphaned metadata: {orphaned_metadata_count} event(s) (run `clams metadata list --orphaned` to inspect or `clams metadata prune` to remove)"
        )?;
    }
    let next = if issue_count > 0 {
        "clams journals issues list"
    } else if unfinished_sync_count > 0 {
        "clams connection sync"
    } else {
        "clams report balance-sheet"
    };
    write!(message, "\nNext: {next}")?;
    record_output(
        message,
        json!({
            "schema": "clams.journals-process.v1",
            "status": publication,
            "publication": publication,
            "generation": generation,
            "journal_count": journal_count,
            "issue_count": issue_count,
            "unfinished_sync_count": unfinished_sync_count,
            "orphaned_metadata_count": orphaned_metadata_count,
            "sources": sources,
            "next_command": next,
        }),
    )
}

#[doc = "How a processing receipt names a journal source."]
const fn source_name(source: JournalSource) -> &'static str {
    match source {
        JournalSource::Statements => "Statements",
        JournalSource::Wallet => "Bitcoin wallet",
        JournalSource::Address => "Bitcoin address",
        JournalSource::CoreLn => "Core Lightning",
        JournalSource::LightningCsv => "Lightning CSV",
        JournalSource::Lnd => "LND",
        JournalSource::Nwc => "NWC",
        JournalSource::Liquid => "Liquid",
        JournalSource::Phoenixd => "Phoenixd",
        JournalSource::Plugin => "Plugin",
        JournalSource::Unattributed | _ => "Unattributed",
    }
}

fn human_row(
    read: &clams_engine::EngineRead<'_>,
    outcome: &JournalSourceOutcome,
) -> CliResult<Vec<String>> {
    let source = source_name(outcome.source);
    let status = match outcome.status {
        JournalSourceStatus::Journaled => "Journaled",
        JournalSourceStatus::NeedsReview => "Needs review",
        JournalSourceStatus::NeedsEvidence => "Needs evidence",
        JournalSourceStatus::NotSynced => "Not synced",
        _ => "Unknown",
    };
    let connection = match outcome.connection_id {
        Some(id) => crate::connection::selector::label(read, id)?,
        None if outcome.source == JournalSource::Unattributed => "No current source".to_owned(),
        None => "All statements".to_owned(),
    };
    Ok(vec![
        source.to_owned(),
        connection,
        status.to_owned(),
        outcome.journal_count.to_string(),
        outcome.issue_count.to_string(),
    ])
}
