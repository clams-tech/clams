#![doc = r" Shared statement import output and corrections."]

use crate::storage::{CliResult, Output, record_output};
use clams_engine::{
    StatementEventCorrection, StatementEventDisposition, StatementImportOutcome,
    StatementImportReceipt,
};
use clams_journal::statement::{MAX_STATEMENT_EVENT_ID_BYTES, MAX_STATEMENT_ORIGINAL_BYTES};
use clams_ledger::Revision;
use serde_json::json;
use std::collections::BTreeMap;
use std::fmt::Write as _;

const fn disposition_label(disposition: StatementEventDisposition) -> &'static str {
    match disposition {
        StatementEventDisposition::Endpoint => "endpoint",
        StatementEventDisposition::LiquidChain => "liquid",
        StatementEventDisposition::Onchain => "onchain",
        StatementEventDisposition::Trade => "trade",
        StatementEventDisposition::Movement => "movement",
        StatementEventDisposition::Review => "review",
        StatementEventDisposition::Unavailable | _ => "unavailable",
    }
}

#[doc = r" History coverage reported by receipts for `source`."]
pub(super) fn history_coverage(source: &str) -> &'static str {
    if matches!(source, "mapped-onchain" | "mapped-liquid") {
        "unknown"
    } else {
        "complete"
    }
}

#[doc = r" How many of `outcomes` hold each current disposition, and how many are conflict reviews of a changed event: `2 trade, 1 review; 1 conflict`."]
pub(super) fn outcome_counts(outcomes: &[StatementImportOutcome]) -> String {
    let mut counts = BTreeMap::<&str, usize>::new();
    for outcome in outcomes {
        let count = counts
            .entry(disposition_label(outcome.current_outcome_disposition))
            .or_default();
        *count = count.saturating_add(1);
    }
    let text = counts
        .into_iter()
        .map(|(label, count)| format!("{count} {label}"))
        .collect::<Vec<_>>()
        .join(", ");
    let conflicts = outcomes
        .iter()
        .filter(|outcome| outcome.outcome_event_id != outcome.requested_event_id)
        .count();
    if conflicts > 0 {
        format!("{text}; {conflicts} conflict")
    } else {
        text
    }
}

pub(super) fn import_output(
    family: &str,
    source: &str,
    imported_at_millis: i64,
    receipt: &StatementImportReceipt,
) -> CliResult<Output> {
    tracing::info!(
        target: "clams::import",
        family,
        source,
        imported = receipt.imported,
        event_count = receipt.event_ids.len(),
        review_count = receipt.review_rows,
        "statement imported"
    );
    let coverage = history_coverage(source);
    let mut message = if receipt.imported {
        format!(
            "Imported {} {family} events with {} review rows; history coverage is {coverage}",
            receipt.event_ids.len(),
            receipt.review_rows
        )
    } else {
        format!("This {family} file was already imported; nothing changed")
    };
    if !receipt.outcomes.is_empty() {
        write!(
            message,
            "\nEvent outcomes: {}\n--json lists each event's current revision, which --correction EVENT_ID=REVISION takes to correct it in a later import",
            outcome_counts(&receipt.outcomes)
        )?;
    }
    let next = receipt.imported.then_some("clams journals process");
    if let Some(command) = next {
        write!(message, "\nNext: {command}")?;
    }
    record_output(
        message,
        json!({
            "schema": "clams.connection-import-statement.v1",
            "source": source,
            "history_coverage": coverage,
            "archive_id": receipt.archive_id,
            "imported": receipt.imported,
            "revision": receipt.revision,
            "imported_at": crate::display::millis_rfc3339(imported_at_millis),
            "event_ids": receipt.event_ids,
            "review_rows": receipt.review_rows,
            "outcomes": receipt.outcomes,
            "next_command": next,
        }),
    )
}

#[doc = r" Binds River's USD amounts to the book's `USD` fiat asset at precision 2, or `None` when"]
#[doc = r" the book has none, which keeps River trades for review."]
pub(super) fn usd_trade(
    read: &clams_engine::EngineRead<'_>,
) -> CliResult<Option<clams_core::river::RiverTradeContext>> {
    Ok(read
        .asset_by_code("USD")?
        .map(|asset| asset.definition)
        .filter(|asset| {
            asset.class == clams_engine::api::catalogue::AssetClass::Fiat && asset.precision == 2
        })
        .map(|asset| clams_core::river::RiverTradeContext {
            usd_asset: asset.id,
        }))
}

#[doc = r" The network of an import into the statement connection `connection`: the supplied"]
#[doc = r" `network`, else the network its earlier imports bound, else the sole Bitcoin network"]
#[doc = r" configured across live connections, else Bitcoin mainnet."]
pub(super) fn network(
    read: &clams_engine::EngineRead<'_>,
    connection: clams_ledger::ConnectionId,
    network: Option<bitcoin::Network>,
) -> CliResult<bitcoin::Network> {
    if let Some(network) = network {
        return Ok(network);
    }
    if let Some(prior) = read.statement_network(connection)? {
        return Ok(prior);
    }
    Ok(inferred_book_network(read)?.unwrap_or(bitcoin::Network::Bitcoin))
}

fn inferred_book_network(
    read: &clams_engine::EngineRead<'_>,
) -> CliResult<Option<bitcoin::Network>> {
    use clams_engine::api::catalogue::ConnectionSettings;
    let mut found: Option<bitcoin::Network> = None;
    let mut cursor = None;
    loop {
        let page = read.connections(cursor.as_ref(), clams_engine::api::PageLimit::default())?;
        for record in &page.items {
            let Some(cfg) = read.connection_configuration(record.id)? else {
                continue;
            };
            let net = match cfg.configuration.settings.as_ref() {
                Some(ConnectionSettings::CoreLn(s)) => Some(s.network),
                Some(ConnectionSettings::Lnd(s)) => Some(s.network),
                Some(ConnectionSettings::Phoenixd(s)) => Some(s.network),
                Some(ConnectionSettings::BitcoinXpub(s)) => Some(s.network),
                Some(ConnectionSettings::BitcoinDescriptor(s)) => Some(s.network),
                Some(ConnectionSettings::BitcoinAddress(s)) => Some(s.network),
                _ => None,
            };
            if let Some(net) = net {
                if let Some(prev) = found {
                    if prev != net {
                        return Ok(None);
                    }
                } else {
                    found = Some(net);
                }
            }
        }
        if page.next.is_none() {
            break;
        }
        cursor = page.next;
    }
    Ok(found)
}

pub(super) fn correction(value: &str) -> CliResult<StatementEventCorrection> {
    let (event_id, revision) = value
        .rsplit_once('=')
        .ok_or("--correction must use EVENT_ID=REVISION")?;
    if event_id.is_empty() || event_id.len() > MAX_STATEMENT_EVENT_ID_BYTES {
        return Err("--correction event ID is empty or exceeds the supported bound".into());
    }
    let revision = revision.parse::<u64>()?;
    if revision == 0 {
        return Err("--correction revision must be greater than zero".into());
    }
    Ok(StatementEventCorrection::new(event_id, Revision(revision)))
}

pub(super) fn read_bounded(path: &std::path::Path) -> CliResult<Vec<u8>> {
    let maximum = u64::try_from(MAX_STATEMENT_ORIGINAL_BYTES)?;
    let original = crate::presentation::read_up_to(path, maximum.saturating_add(1))?;
    if original.len() > MAX_STATEMENT_ORIGINAL_BYTES {
        return Err(format!(
            "Statement input exceeds the {MAX_STATEMENT_ORIGINAL_BYTES}-byte input limit"
        )
        .into());
    }
    Ok(original)
}
