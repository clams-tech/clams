#![doc = "Collects connection, journal, rate, customization and next-step summaries for `clams status`."]

use std::num::NonZeroU32;

use clams_engine::{
    EngineRead, JournalGenerationError, ProjectionError,
    api::{
        ConnectionKind, ConnectionState, PageLimit, catalogue::AccountOrigin,
        event_metadata::EventMetadataCounts,
    },
    connections::LastSync,
    plugins::installed_plugins,
};
use clams_rates::{CurrencyPair, FiatCode};
use serde_json::json;

use super::{ConnectionSummary, CustomizationsSummary, JournalSummary, RatesSummary};
use crate::storage::CliResult;

const CONNECTION_PAGE_SIZE: u32 = 200;

pub(super) fn reporting_fiat_code(
    read: &EngineRead<'_>,
    reporting_currency: Option<clams_ledger::AssetId>,
) -> CliResult<Option<String>> {
    match reporting_currency {
        Some(id) => Ok(read.asset(id)?.map(|record| record.definition.code)),
        None => Ok(None),
    }
}

pub(super) fn summarize_connections(read: &EngineRead<'_>) -> CliResult<ConnectionSummary> {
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
    let presence = read.connection_material_presence(id, kind)?;
    let last_sync_error = read.connection_last_sync_error(id)?;
    if read.connection_policy(id)?.is_some() {
        summary.connection_policy_count = summary.connection_policy_count.saturating_add(1);
    }
    let selector = lightning_selector(id, label);
    if requires_saved_credentials(kind) && summary.first_lightning_selector.is_none() {
        summary.first_lightning_selector = Some(selector.clone());
    }
    let (state, item_next) = classify_connection(
        read,
        &ConnectionFacts {
            id,
            selector: &selector,
            kind,
            configured,
            credential_saved: presence.credential_saved,
            last_sync: &last_sync,
            last_sync_error: last_sync_error.as_ref().map(|(msg, _)| msg.as_str()),
        },
        summary,
    )?;
    summary.total = summary.total.saturating_add(1);
    let error_at = last_sync_error
        .as_ref()
        .and_then(|(_, secs)| clams_ledger::Timestamp::from_timestamp(*secs, 0))
        .map(clams_ledger::Timestamp::to_rfc3339);
    summary.items.push(json!({
        "connection_id": id.to_string(),
        "label": label,
        "kind": kind.as_str(),
        "state": state,
        "credentials_saved": presence.credential_saved,
        "last_sync": last_sync.time().map(crate::display::source_rfc3339),
        "last_sync_error": last_sync_error.as_ref().map(|(msg, _)| msg),
        "last_sync_error_at": error_at,
        "data_revision": read.connection_data_revision(id)?,
        "next_command": item_next,
    }));
    Ok(())
}

struct ConnectionFacts<'a> {
    id: clams_ledger::ConnectionId,
    selector: &'a str,
    kind: ConnectionKind,
    configured: bool,
    credential_saved: Option<bool>,
    last_sync: &'a LastSync,
    last_sync_error: Option<&'a str>,
}

fn classify_connection(
    read: &EngineRead<'_>,
    facts: &ConnectionFacts<'_>,
    summary: &mut ConnectionSummary,
) -> CliResult<(&'static str, Option<String>)> {
    let ConnectionFacts {
        id,
        selector,
        kind,
        configured,
        credential_saved,
        last_sync,
        last_sync_error,
    } = *facts;
    if !kind.has_configure_command()
        || (!configured
            && matches!(kind, ConnectionKind::Lnd | ConnectionKind::CoreLn)
            && read.has_node_archive_records(id)?)
    {
        summary.import_only = summary.import_only.saturating_add(1);
        return Ok((
            "import_only",
            Some(format!("clams connection import {selector} --help")),
        ));
    }
    if !configured {
        summary.unconfigured = summary.unconfigured.saturating_add(1);
        return Ok((
            "unconfigured",
            Some(format!("clams connection update {selector} --help")),
        ));
    }
    if kind == ConnectionKind::Plugin && credential_saved == Some(false) {
        summary.needs_authorization = summary.needs_authorization.saturating_add(1);
        let command = format!("clams connection authorize {selector}");
        if summary.first_auth_command.is_none() {
            summary.first_auth_command = Some(command.clone());
        }
        return Ok(("needs_authorization", Some(command)));
    }
    if requires_saved_credentials(kind) && credential_saved == Some(false) {
        summary.needs_credentials = summary.needs_credentials.saturating_add(1);
        let command = format!("clams connection update {selector} --help");
        if summary.first_credential_command.is_none() {
            summary.first_credential_command = Some(command.clone());
        }
        return Ok(("needs_credentials", Some(command)));
    }
    if last_sync_error.is_some() {
        summary.sync_failed = summary.sync_failed.saturating_add(1);
        let command = format!("clams connection get {selector}");
        if summary.first_sync_failed_command.is_none() {
            summary.first_sync_failed_command = Some(command.clone());
        }
        return Ok(("sync_failed", Some(command)));
    }
    if matches!(last_sync, LastSync::At(_)) {
        summary.synced = summary.synced.saturating_add(1);
        Ok(("synced", None))
    } else {
        summary.never_synced = summary.never_synced.saturating_add(1);
        Ok((
            "never_synced",
            Some(format!("clams connection sync {selector}")),
        ))
    }
}

const fn requires_saved_credentials(kind: ConnectionKind) -> bool {
    matches!(
        kind,
        ConnectionKind::CoreLn
            | ConnectionKind::Lnd
            | ConnectionKind::Nwc
            | ConnectionKind::Phoenixd
    )
}

fn lightning_selector(id: clams_ledger::ConnectionId, label: &str) -> String {
    if label.is_empty() {
        id.to_string()
    } else if label.chars().any(char::is_whitespace) {
        format!("\"{label}\"")
    } else {
        label.to_owned()
    }
}

pub(super) fn summarize_journals(read: &EngineRead<'_>) -> CliResult<JournalSummary> {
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

pub(super) fn summarize_rates(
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
    let status = match coverage.latest {
        None => "missing",
        Some(latest) => {
            let now_hour = clams_rates::UtcHour::floor_unix_seconds(
                crate::display::now_timestamp().timestamp(),
            )?;
            if now_hour.hours_since(latest) > crate::report::fiat::UPSTREAM_LAG_HOURS {
                "stale"
            } else {
                "available"
            }
        }
    };
    Ok(Some(RatesSummary {
        pair: pair.to_string(),
        fiat,
        status,
        archive_through: coverage.archive_through,
        latest: coverage.latest,
    }))
}

pub(super) fn summarize_customizations(
    read: &EngineRead<'_>,
    settings: &clams_engine::Settings,
    connections: &ConnectionSummary,
) -> CliResult<CustomizationsSummary> {
    let gains_policy_count = settings
        .gains
        .as_ref()
        .map_or(0, |schedule| schedule.later().len().saturating_add(1));
    let mut custom_account_count: usize = 0;
    let mut cursor = None;
    loop {
        let page = read.accounts(cursor.as_ref(), PageLimit::default())?;
        for record in &page.items {
            if record.definition.origin == AccountOrigin::Custom {
                custom_account_count = custom_account_count.saturating_add(1);
            }
        }
        if page.next.is_none() {
            break;
        }
        cursor = page.next;
    }
    let designation_count = read.lot_designations()?.len();
    Ok(CustomizationsSummary {
        gains_policy_count,
        custom_account_count,
        tor_proxy_configured: settings.tor_proxy.is_some(),
        installed_plugin_count: count_installed_plugins()?,
        connection_policy_count: connections.connection_policy_count,
        designation_count,
    })
}

pub(super) fn count_installed_plugins() -> CliResult<usize> {
    let directory = crate::args::plugins_dir();
    if !directory.exists() {
        return Ok(0);
    }
    Ok(installed_plugins(&directory)?.len())
}

pub(super) fn next_steps(
    connections: &ConnectionSummary,
    journals: &JournalSummary,
    rates: Option<&RatesSummary>,
    metadata: EventMetadataCounts,
    inactive_transfer_links: u64,
) -> Vec<String> {
    let mut steps = Vec::new();
    if connections.total == 0 {
        steps.push("clams connection add --help".to_owned());
        return steps;
    }
    push_connection_steps(connections, journals, &mut steps);
    if journals.issue_count > 0 {
        steps.push("clams journals issues list".to_owned());
    }
    if let Some(rates) = rates
        && matches!(rates.status, "missing" | "stale")
    {
        steps.push(crate::rates::sync_command(&rates.fiat));
    }
    if metadata.orphaned > 0 {
        steps.push("clams metadata list --orphaned".to_owned());
    }
    if inactive_transfer_links > 0 {
        steps.push("clams journals transfer list --inactive".to_owned());
    }
    if steps.is_empty() {
        steps.push("clams report balance-sheet".to_owned());
        if let Some(selector) = connections.first_lightning_selector.as_deref() {
            steps.push(format!("clams report lightning-pnl {selector}"));
        }
    }
    steps
}

fn push_connection_steps(
    connections: &ConnectionSummary,
    journals: &JournalSummary,
    steps: &mut Vec<String>,
) {
    if let Some(command) = connections.first_auth_command.as_ref() {
        steps.push(command.clone());
    }
    if let Some(command) = connections.first_credential_command.as_ref() {
        steps.push(command.clone());
    }
    if connections.unconfigured > 0 {
        steps.push("clams connection update --help".to_owned());
    }
    let has_data = connections.synced > 0 || connections.import_only > 0;
    if journals.state != "fresh" && has_data {
        steps.push("clams journals process".to_owned());
    }
    if connections.never_synced > 0 {
        steps.push("clams connection sync".to_owned());
    }
    if let Some(command) = connections.first_sync_failed_command.as_ref() {
        steps.push(command.clone());
    }
    if journals.state != "fresh" && !has_data {
        steps.push("clams journals process".to_owned());
    }
}
