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
        StatementEventDisposition::Unavailable => "unavailable",
    }
}

#[doc = r" History coverage reported by receipts for `source`."]
pub(super) fn history_coverage(source: &str) -> &'static str {
    if matches!(source, "mapped-onchain" | "mapped-liquid") {
        "unasserted"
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
            "schema": "clams.connection-import.v1",
            "source": source,
            "history_coverage": coverage,
            "archive_id": receipt.archive_id,
            "imported": receipt.imported,
            "revision": receipt.revision,
            "imported_at_millis": imported_at_millis,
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
            asset.class == clams_storage_sqlite::api::catalogue::AssetClass::Fiat
                && asset.precision == 2
        })
        .map(|asset| clams_core::river::RiverTradeContext {
            usd_asset: asset.id,
        }))
}

#[doc = r" The network of an import into the statement connection `connection`: the supplied"]
#[doc = r" `network`, else the network its earlier imports bound, else Bitcoin mainnet."]
pub(super) fn network(
    read: &clams_engine::EngineRead<'_>,
    connection: clams_ledger::ConnectionId,
    network: Option<bitcoin::Network>,
) -> CliResult<bitcoin::Network> {
    if let Some(network) = network {
        return Ok(network);
    }
    Ok(read
        .statement_network(connection)?
        .unwrap_or(bitcoin::Network::Bitcoin))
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
    Ok(StatementEventCorrection {
        event_id: event_id.to_owned(),
        expected_revision: Revision(revision),
    })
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
