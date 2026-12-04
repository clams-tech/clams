#![doc = "Shared receipt and preview rendering for offline LND and Core Lightning JSON imports."]

use std::fmt::Write as _;

use bitcoin::Network;
use clams_ledger::ConnectionId;
use serde_json::{Value, json};

use crate::args::removal::ConfirmArgs;
use crate::storage::{CliResult, Output, record_output};

pub(crate) struct NodePreviewSummary<'a> {
    pub(crate) source: &'static str,
    pub(crate) family: &'static str,
    pub(crate) dataset: &'a str,
    pub(crate) network: Network,
    pub(crate) records: usize,
    pub(crate) skipped: usize,
    pub(crate) review_rows: usize,
    pub(crate) existing_snapshot_rows: u64,
}

pub(crate) struct NodeReceiptSummary<'a> {
    pub(crate) source: &'static str,
    pub(crate) family: &'static str,
    pub(crate) dataset: &'a str,
    pub(crate) network: Network,
    pub(crate) changed: bool,
    pub(crate) records: usize,
    pub(crate) skipped: usize,
    pub(crate) review_rows: usize,
    pub(crate) chain_fill: Option<(u64, u64)>,
}

pub(crate) fn preview_output(summary: &NodePreviewSummary<'_>) -> CliResult<Output> {
    let mut message = format!(
        "Preview of {} {} ({}): {} record(s), {} skipped, {} review row(s); nothing was imported",
        summary.family,
        summary.dataset,
        summary.network,
        summary.records,
        summary.skipped,
        summary.review_rows
    );
    if summary.existing_snapshot_rows > 0 {
        write!(
            message,
            "\nApplying this snapshot replaces {} existing archived {} row(s).",
            summary.existing_snapshot_rows, summary.dataset
        )?;
    }
    record_output(
        message,
        json!({
            "schema": "clams.connection-import-nodes-preview.v1",
            "source": summary.source,
            "dataset": summary.dataset,
            "network": summary.network,
            "history_coverage": "partial",
            "records": summary.records,
            "skipped": summary.skipped,
            "review_rows": summary.review_rows,
            "existing_snapshot_rows": summary.existing_snapshot_rows,
        }),
    )
}

pub(crate) fn confirm_snapshot_replace(
    confirm: ConfirmArgs,
    connection_id: ConnectionId,
    dataset: &str,
    existing_rows: u64,
) -> CliResult<()> {
    if existing_rows == 0 {
        return Ok(());
    }
    crate::presentation::confirm_removal(
        confirm.into(),
        &format!(
            "replacing {existing_rows} existing {dataset} snapshot row(s) on connection {connection_id}"
        ),
    )
}

pub(crate) fn receipt_output(summary: &NodeReceiptSummary<'_>) -> CliResult<Output> {
    let next = summary.changed.then_some("clams journals process");
    let mut message = if summary.changed {
        format!(
            "Imported {} {} {} record(s) on {} ({} skipped, {} review row(s)); history coverage is partial",
            summary.records,
            summary.family,
            summary.dataset,
            summary.network,
            summary.skipped,
            summary.review_rows
        )
    } else {
        format!(
            "This {} {} file matches the records already imported; nothing changed",
            summary.family, summary.dataset
        )
    };
    if let Some((requested, committed)) = summary.chain_fill {
        write!(
            message,
            "\nHydrated {committed} of {requested} missing channel transaction(s)."
        )?;
    }
    if let Some(command) = next {
        write!(message, "\nNext: {command}")?;
    }
    let chain_fill: Value = summary.chain_fill.map_or(
        Value::Null,
        |(requested, committed)| json!({ "requested": requested, "committed": committed }),
    );
    record_output(
        message,
        json!({
            "schema": "clams.connection-import-nodes.v1",
            "source": summary.source,
            "dataset": summary.dataset,
            "network": summary.network,
            "history_coverage": "partial",
            "imported": summary.changed,
            "records": summary.records,
            "skipped": summary.skipped,
            "review_rows": summary.review_rows,
            "chain_fill": chain_fill,
            "next_command": next,
        }),
    )
}
