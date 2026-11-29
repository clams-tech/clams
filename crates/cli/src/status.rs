#![doc = "Read-only book readiness summary covering settings, connections, journals, rates and the next command."]

use std::{fmt::Write as _, num::NonZeroU32};

use clams_engine::{
    EngineError, EngineRead, JournalGenerationError, LocalEngine, LocalEngineFactory,
    ProjectionError, RootError, connections::LastSync,
};
use clams_rates::{CurrencyPair, FiatCode, UtcHour};
use clams_storage_sqlite::api::{ConnectionState, PageLimit};
use clap::Args;
use serde_json::{Value, json};

use crate::{
    storage::{CliResult, Output, record_output},
    table,
};

const SCHEMA: &str = "clams.status.v1";
const CONNECTION_PAGE_SIZE: u32 = 200;

#[doc = "Arguments for `clams status`."]
#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams status\n  clams status --json\n\nRead-only summary of book readiness, connections, journals, exchange rates and the next recommended command. Never creates a book or contacts a provider.",
    after_long_help = "Examples:\n  clams status\n  clams status --json\n  clams status --root /path/to/book\n\nInspects the selected data root without creating it or contacting any provider. When no book exists yet, exits 0 with book=missing and next_command=\"clams setup\". When a book exists, reports settings, active connection sync states, journal generation freshness, reporting-currency rate coverage and the highest-priority next_command.\n\nJSON returns schema clams.status.v1. Exit 0 means the status was read (including a missing book); exit 1 means the root exists but cannot be opened or read."
)]
pub(crate) struct StatusArgs {}

#[derive(Default)]
struct ConnectionSummary {
    total: usize,
    synced: usize,
    never_synced: usize,
    import_only: usize,
    unconfigured: usize,
    items: Vec<Value>,
}

struct JournalSummary {
    state: &'static str,
    generation: Option<u64>,
    journal_count: u64,
    issue_count: u64,
}

struct RatesSummary {
    pair: String,
    fiat: FiatCode,
    status: &'static str,
    archive_through: Option<UtcHour>,
    latest: Option<UtcHour>,
}

pub(crate) fn run() -> CliResult<Output> {
    let root = crate::args::data_root();
    let engine = match LocalEngine::open(&root, &LocalEngineFactory::default()) {
        Ok(engine) => engine,
        Err(EngineError::Root(RootError::Missing(_))) => return missing_book(&root),
        Err(error) => return Err(error.into()),
    };
    let read = engine.read()?;
    let info = read.root_info()?;
    let settings = read.settings()?;
    let reporting_fiat = reporting_fiat_code(&read, info.reporting_currency)?;
    let method = settings.effective_method().as_str();
    let connections = summarize_connections(&read)?;
    let journals = summarize_journals(&read)?;
    let rates = summarize_rates(&read, reporting_fiat.as_deref())?;
    let metadata = read.event_metadata_counts()?;
    let inactive_transfer_links = read.inactive_transfer_link_count()?;
    let next = next_command(&connections, &journals, rates.as_ref());
    let summary = BookSummary {
        root: &root,
        reporting_fiat: reporting_fiat.as_deref(),
        method,
        connections: &connections,
        journals: &journals,
        rates: rates.as_ref(),
        metadata,
        inactive_transfer_links,
        next: &next,
    };
    let message = render_human(&summary)?;
    record_output(
        message,
        json!({
            "schema": SCHEMA,
            "book": "ready",
            "root": root,
            "root_revision": info.data_revision.0,
            "reporting_fiat": reporting_fiat,
            "method": method,
            "connections": {
                "total": connections.total,
                "synced": connections.synced,
                "never_synced": connections.never_synced,
                "import_only": connections.import_only,
                "unconfigured": connections.unconfigured,
                "items": connections.items,
            },
            "journals": {
                "state": journals.state,
                "generation": journals.generation,
                "journal_count": journals.journal_count,
                "issue_count": journals.issue_count,
            },
            "metadata": metadata,
            "inactive_transfer_links": inactive_transfer_links,
            "rates": rates.as_ref().map(|rate| json!({
                "pair": rate.pair,
                "status": rate.status,
                "archive_through": crate::rates::hour_json(rate.archive_through),
                "latest": crate::rates::hour_json(rate.latest),
            })),
            "next_command": next,
        }),
    )
}

fn missing_book(root: &std::path::Path) -> CliResult<Output> {
    let next = "clams setup";
    let message = format!("Book: missing ({})\nNext: {next}", root.display());
    record_output(
        message,
        json!({
            "schema": SCHEMA,
            "book": "missing",
            "root": root,
            "root_revision": null,
            "reporting_fiat": null,
            "method": null,
            "connections": {
                "total": 0,
                "synced": 0,
                "never_synced": 0,
                "import_only": 0,
                "unconfigured": 0,
                "items": [],
            },
            "journals": {
                "state": "missing",
                "generation": null,
                "journal_count": 0,
                "issue_count": 0,
            },
            "metadata": {
                "total": 0,
                "attached": 0,
                "orphaned": 0,
            },
            "inactive_transfer_links": 0,
            "rates": null,
            "next_command": next,
        }),
    )
}

fn reporting_fiat_code(
    read: &EngineRead<'_>,
    reporting_currency: Option<clams_ledger::AssetId>,
) -> CliResult<Option<String>> {
    match reporting_currency {
        Some(id) => Ok(read.asset(id)?.map(|record| record.definition.code)),
        None => Ok(None),
    }
}

fn summarize_connections(read: &EngineRead<'_>) -> CliResult<ConnectionSummary> {
    let limit = PageLimit::new(
        NonZeroU32::new(CONNECTION_PAGE_SIZE).ok_or("status connection page size is zero")?,
    )?;
    let mut summary = ConnectionSummary::default();
    let mut cursor = None;
    loop {
        let page =
            read.connection_descriptors_by_label(ConnectionState::Active, cursor.as_ref(), limit)?;
        for descriptor in &page.items {
            record_connection(read, descriptor, &mut summary)?;
        }
        if page.next.is_none() {
            break;
        }
        cursor = page.next;
    }
    Ok(summary)
}

fn record_connection(
    read: &EngineRead<'_>,
    descriptor: &clams_engine::connections::ConnectionDescriptor,
    summary: &mut ConnectionSummary,
) -> CliResult<()> {
    let id = descriptor.connection.id;
    let kind = descriptor.connection.kind;
    let label = descriptor
        .configuration
        .as_ref()
        .map_or("", |record| record.configuration.label.as_str());
    let configured = descriptor
        .configuration
        .as_ref()
        .is_some_and(|record| record.configuration.settings.is_some());
    let last_sync = match descriptor.configuration.as_ref() {
        Some(record) => crate::connection::display::last_sync(read, id, record)?,
        None => LastSync::NotRecorded,
    };
    let state = if !kind.has_configure_command()
        || (!configured
            && matches!(
                kind,
                clams_storage_sqlite::api::ConnectionKind::Lnd
                    | clams_storage_sqlite::api::ConnectionKind::CoreLn
            )
            && read.has_node_archive_records(id)?)
    {
        summary.import_only = summary.import_only.saturating_add(1);
        "import_only"
    } else if !configured {
        summary.unconfigured = summary.unconfigured.saturating_add(1);
        "unconfigured"
    } else if matches!(last_sync, LastSync::At(_)) {
        summary.synced = summary.synced.saturating_add(1);
        "synced"
    } else {
        summary.never_synced = summary.never_synced.saturating_add(1);
        "never_synced"
    };
    summary.total = summary.total.saturating_add(1);
    summary.items.push(json!({
        "connection_id": id.to_string(),
        "label": label,
        "kind": kind.as_str(),
        "state": state,
        "last_sync": serde_json::to_value(last_sync.time())?,
        "data_revision": read.connection_data_revision(id)?,
    }));
    Ok(())
}

fn summarize_journals(read: &EngineRead<'_>) -> CliResult<JournalSummary> {
    match read.fresh_generation() {
        Ok(fresh) => Ok(JournalSummary {
            state: "fresh",
            generation: Some(fresh.generation.0),
            journal_count: fresh.journal_count,
            issue_count: fresh.issue_count,
        }),
        Err(ProjectionError::Generation(JournalGenerationError::Missing)) => Ok(JournalSummary {
            state: "missing",
            generation: None,
            journal_count: 0,
            issue_count: 0,
        }),
        Err(ProjectionError::Generation(JournalGenerationError::Stale)) => {
            let active = read.active_generation()?;
            Ok(JournalSummary {
                state: "stale",
                generation: active.as_ref().map(|item| item.generation.0),
                journal_count: active.as_ref().map_or(0, |item| item.journal_count),
                issue_count: active.as_ref().map_or(0, |item| item.issue_count),
            })
        }
        Err(error) => Err(error.into()),
    }
}

fn summarize_rates(
    read: &EngineRead<'_>,
    reporting_fiat: Option<&str>,
) -> CliResult<Option<RatesSummary>> {
    let Some(code) = reporting_fiat else {
        return Ok(None);
    };
    let Ok(fiat) = FiatCode::parse(code) else {
        return Ok(None);
    };
    let pair = CurrencyPair::btc_to(fiat.clone());
    let coverage = read.rate_coverage(&pair)?;
    let status = if coverage.latest.is_some() {
        "available"
    } else {
        "missing"
    };
    Ok(Some(RatesSummary {
        pair: pair.to_string(),
        fiat,
        status,
        archive_through: coverage.archive_through,
        latest: coverage.latest,
    }))
}

fn next_command(
    connections: &ConnectionSummary,
    journals: &JournalSummary,
    rates: Option<&RatesSummary>,
) -> String {
    if connections.total == 0 {
        return "clams connection add --help".to_owned();
    }
    if connections.unconfigured > 0 {
        return "clams connection update --help".to_owned();
    }
    if connections.never_synced > 0 {
        return "clams connection sync".to_owned();
    }
    if journals.state != "fresh" {
        return "clams journals process".to_owned();
    }
    if journals.issue_count > 0 {
        return "clams journals issues list".to_owned();
    }
    if let Some(rates) = rates
        && rates.status == "missing"
    {
        return crate::rates::sync_command(&rates.fiat);
    }
    "clams report balance-sheet".to_owned()
}

struct BookSummary<'a> {
    root: &'a std::path::Path,
    reporting_fiat: Option<&'a str>,
    method: &'a str,
    connections: &'a ConnectionSummary,
    journals: &'a JournalSummary,
    rates: Option<&'a RatesSummary>,
    metadata: clams_storage_sqlite::api::event_metadata::EventMetadataCounts,
    inactive_transfer_links: u64,
    next: &'a str,
}

fn render_human(summary: &BookSummary<'_>) -> CliResult<String> {
    let connections_text = format!(
        "{} active ({} synced, {} never synced, {} import-only, {} unconfigured)",
        summary.connections.total,
        summary.connections.synced,
        summary.connections.never_synced,
        summary.connections.import_only,
        summary.connections.unconfigured,
    );
    let journals_text = match summary.journals.generation {
        Some(generation) => format!(
            "{} (generation {generation}, {} journal(s), {} issue(s))",
            summary.journals.state, summary.journals.journal_count, summary.journals.issue_count,
        ),
        None => summary.journals.state.to_owned(),
    };
    let metadata_text = if summary.metadata.orphaned > 0 {
        format!(
            "{} event(s) ({} orphaned — inspect with `clams metadata list --orphaned`)",
            summary.metadata.total, summary.metadata.orphaned
        )
    } else {
        format!("{} event(s)", summary.metadata.total)
    };
    let rates_text = match summary.rates {
        Some(rate) => format!(
            "{} ({}; latest {})",
            rate.pair,
            rate.status,
            crate::rates::hour_text(rate.latest),
        ),
        None => "unset".to_owned(),
    };
    let mut fields = vec![
        vec![
            "Book".to_owned(),
            format!("ready ({})", summary.root.display()),
        ],
        vec![
            "Reporting fiat".to_owned(),
            summary.reporting_fiat.unwrap_or("unset").to_owned(),
        ],
        vec!["Lot method".to_owned(), summary.method.to_owned()],
        vec!["Connections".to_owned(), connections_text],
        vec!["Journals".to_owned(), journals_text],
        vec!["Metadata".to_owned(), metadata_text],
    ];
    if summary.inactive_transfer_links > 0 {
        fields.push(vec![
            "Transfer links".to_owned(),
            format!(
                "{} inactive (inspect with `clams journals transfer list --inactive`)",
                summary.inactive_transfer_links
            ),
        ]);
    }
    fields.push(vec!["Rates".to_owned(), rates_text]);
    let mut text = table::fields(&fields);
    write!(text, "\nNext: {}", summary.next)?;
    Ok(text)
}
