#![doc = "Read-only book readiness summary covering settings, connections, journals, rates and next steps."]

mod collect;
mod render;

use clams_engine::{
    Engine, EngineError, LocalEngineFactory, RootError, api::event_metadata::EventMetadataCounts,
};
use clams_rates::{FiatCode, UtcHour};
use clap::Args;
use serde_json::{Value, json};

use crate::storage::{CliResult, Output, record_output};

const SCHEMA: &str = "clams.status.v1";

#[doc = "Arguments for `clams status`."]
#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams status\n  clams status --json\n\nRead-only summary of book readiness, connections, journals, exchange rates, customizations and next steps. Never creates a book or contacts a provider.",
    after_long_help = "Examples:\n  clams status\n  clams status --json\n  clams status --root /path/to/book\n\nInspects the selected data root without creating it or contacting any provider. When no book exists yet, exits 0 with book=missing and next_command=\"clams setup\". When a book exists, reports settings, active connection sync and credential states, journal generation freshness, reporting-currency rate coverage, book customizations, next_command and an ordered next_steps list.\n\nJSON returns schema clams.status.v1. Exit 0 means the status was read (including a missing book); exit 1 means the root exists but cannot be opened or read."
)]
pub(crate) struct StatusArgs {}

#[derive(Default)]
pub(super) struct ConnectionSummary {
    pub total: usize,
    pub synced: usize,
    pub sync_failed: usize,
    pub never_synced: usize,
    pub needs_authorization: usize,
    pub needs_credentials: usize,
    pub import_only: usize,
    pub unconfigured: usize,
    pub connection_policy_count: usize,
    pub first_auth_command: Option<String>,
    pub first_credential_command: Option<String>,
    pub first_sync_failed_command: Option<String>,
    pub first_lightning_selector: Option<String>,
    pub items: Vec<Value>,
}

pub(super) struct JournalSummary {
    pub state: &'static str,
    pub generation: Option<u64>,
    pub journal_count: u64,
    pub issue_count: u64,
}

pub(super) struct RatesSummary {
    pub pair: String,
    pub fiat: FiatCode,
    pub status: &'static str,
    pub archive_through: Option<UtcHour>,
    pub latest: Option<UtcHour>,
}

#[derive(Default)]
pub(super) struct CustomizationsSummary {
    pub gains_policy_count: usize,
    pub custom_account_count: usize,
    pub tor_proxy_configured: bool,
    pub installed_plugin_count: usize,
    pub connection_policy_count: usize,
    pub designation_count: usize,
}

pub(super) struct BookSummary<'a> {
    pub root: &'a std::path::Path,
    pub reporting_fiat: Option<&'a str>,
    pub method: &'a str,
    pub connections: &'a ConnectionSummary,
    pub journals: &'a JournalSummary,
    pub rates: Option<&'a RatesSummary>,
    pub metadata: EventMetadataCounts,
    pub inactive_transfer_links: u64,
    pub customizations: &'a CustomizationsSummary,
    pub next: &'a str,
}

pub(crate) fn run() -> CliResult<Output> {
    let root = crate::args::data_root();
    let engine = match Engine::open(&root, &LocalEngineFactory::default()) {
        Ok(engine) => engine,
        Err(EngineError::Root(RootError::Missing(_))) => return missing_book(&root),
        Err(error) => return Err(error.into()),
    };
    let read = engine.read()?;
    let info = read.root_info()?;
    let settings = read.settings()?;
    let reporting_fiat = collect::reporting_fiat_code(&read, info.reporting_currency)?;
    let method = settings.effective_method().as_str();
    let connections = collect::summarize_connections(&read)?;
    let journals = collect::summarize_journals(&read)?;
    let rates = collect::summarize_rates(&read, reporting_fiat.as_deref())?;
    let metadata = read.event_metadata_counts()?;
    let inactive_transfer_links = read.inactive_transfer_link_count()?;
    let customizations = collect::summarize_customizations(&read, &settings, &connections)?;
    let steps = collect::next_steps(
        &connections,
        &journals,
        rates.as_ref(),
        metadata,
        inactive_transfer_links,
    );
    let next = steps
        .first()
        .cloned()
        .unwrap_or_else(|| "clams report balance-sheet".to_owned());
    let summary = BookSummary {
        root: &root,
        reporting_fiat: reporting_fiat.as_deref(),
        method,
        connections: &connections,
        journals: &journals,
        rates: rates.as_ref(),
        metadata,
        inactive_transfer_links,
        customizations: &customizations,
        next: &next,
    };
    let message = render::human(&summary)?;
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
                "sync_failed": connections.sync_failed,
                "never_synced": connections.never_synced,
                "needs_authorization": connections.needs_authorization,
                "needs_credentials": connections.needs_credentials,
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
            "customizations": {
                "gains_policy_count": customizations.gains_policy_count,
                "custom_account_count": customizations.custom_account_count,
                "tor_proxy_configured": customizations.tor_proxy_configured,
                "installed_plugin_count": customizations.installed_plugin_count,
                "connection_policy_count": customizations.connection_policy_count,
                "designation_count": customizations.designation_count,
            },
            "rates": rates.as_ref().map(|rate| json!({
                "pair": rate.pair,
                "status": rate.status,
                "archive_through": crate::rates::hour_json(rate.archive_through),
                "latest": crate::rates::hour_json(rate.latest),
            })),
            "next_command": next,
            "next_steps": steps,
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
                "sync_failed": 0,
                "never_synced": 0,
                "needs_authorization": 0,
                "needs_credentials": 0,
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
            "customizations": {
                "gains_policy_count": 0,
                "custom_account_count": 0,
                "tor_proxy_configured": false,
                "installed_plugin_count": collect::count_installed_plugins()?,
                "connection_policy_count": 0,
                "designation_count": 0,
            },
            "rates": null,
            "next_command": next,
            "next_steps": [next],
        }),
    )
}
