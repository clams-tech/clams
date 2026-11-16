#![doc = "Publishes journals and dispatches journal browsing, counts and accounting issues."]

mod account;
mod issues;
pub(crate) use issues::{report_json as issue_report_json, report_reason as issue_report_reason};
mod read;
pub(crate) use read::selection;
mod transfer;

use clams_engine::{
    CancellationToken, JournalSource, JournalSourceOutcome, JournalSourceStatus, LocalEngine,
    LocalEngineFactory, ProcessJournalsRequest, ProcessPublicationStatus,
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
        JournalsCommand::Account(args) => account::run(args.command),
        JournalsCommand::List(args) => read::list(&args),
        JournalsCommand::Get(args) => read::get(&args),
        JournalsCommand::Count(args) => read::count(&args),
        JournalsCommand::Process(args) => process(&args),
        JournalsCommand::Issues(args) => issues::run(&args),
    }
}

fn process(args: &ProcessArgs) -> CliResult<Output> {
    presentation::notice("Processing journals.")?;
    let mut engine =
        LocalEngine::open_or_create(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let receipt = engine.process_journals(
        &ProcessJournalsRequest { full: args.full },
        &CancellationToken::default(),
    )?;
    let publication = match receipt.publication {
        ProcessPublicationStatus::Published => "published",
        ProcessPublicationStatus::Unchanged => "unchanged",
    };
    let sources = receipt
        .sources
        .iter()
        .map(|outcome| {
            json!({
                "source": outcome.source,
                "connection_id": outcome.connection_id.map(|id| id.to_string()),
                "status": outcome.status,
                "record_count": outcome.record_count,
                "journal_count": outcome.journal_count,
                "issue_count": outcome.issue_count,
                "coverage": outcome.coverage,
            })
        })
        .collect::<Vec<_>>();
    let generation = receipt.published.generation.0;
    let journal_count = receipt.published.journal_count;
    let issue_count = receipt.published.issue_count;
    let mut message = match receipt.publication {
        ProcessPublicationStatus::Published => format!(
            "Processed {} source(s) into journal generation {generation} with {journal_count} journal(s)",
            receipt.processed_source_count(),
        ),
        ProcessPublicationStatus::Unchanged => format!(
            "Journal generation {generation} was already current with {journal_count} journal(s)",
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
    message.push_str(&table::render(
        &["SOURCE", "CONNECTION", "STATUS", "JOURNALS", "ISSUES"],
        &receipt.sources.iter().map(human_row).collect::<Vec<_>>(),
    ));
    record_output(
        message,
        json!({
            "schema": "clams.journals-process.v1",
            "publication": publication,
            "generation": generation,
            "journal_count": journal_count,
            "issue_count": issue_count,
            "unfinished_sync_count": unfinished_sync_count,
            "sources": sources,
        }),
    )
}

fn human_row(outcome: &JournalSourceOutcome) -> Vec<String> {
    let source = match outcome.source {
        JournalSource::Statements => "Statements",
        JournalSource::Wallet => "Bitcoin wallet",
        JournalSource::Address => "Bitcoin address",
        JournalSource::CoreLn => "Core Lightning",
        JournalSource::Lnd => "LND",
        JournalSource::Nwc => "NWC",
        JournalSource::Liquid => "Liquid",
        JournalSource::Phoenixd => "Phoenixd",
        JournalSource::Plugin => "Plugin",
        JournalSource::Unattributed => "Unattributed",
    };
    let status = match outcome.status {
        JournalSourceStatus::Journaled => "Journaled",
        JournalSourceStatus::NeedsReview => "Needs review",
        JournalSourceStatus::NeedsEvidence => "Needs evidence",
        JournalSourceStatus::NotSynced => "Not synced",
    };
    vec![
        source.to_owned(),
        outcome.connection_id.map_or_else(
            || {
                if outcome.source == JournalSource::Unattributed {
                    "No current source".to_owned()
                } else {
                    "All statements".to_owned()
                }
            },
            |id| id.to_string(),
        ),
        status.to_owned(),
        outcome.journal_count.to_string(),
        outcome.issue_count.to_string(),
    ]
}
