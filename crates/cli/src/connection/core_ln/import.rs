#![doc = "Offline import and preview of raw Core Lightning JSON exports."]

use clams_engine::connections::CoreLnJsonImportRequest;

use super::super::import::node_output::{
    NodePreviewSummary, NodeReceiptSummary, confirm_snapshot_replace, preview_output,
    receipt_output,
};
use super::super::{selector, statement};
use crate::args::connection::import::ImportArgs;
use crate::storage::{CliResult, Output};

pub(in crate::connection) fn import(args: &ImportArgs) -> CliResult<Output> {
    let cli_dataset = args
        .dataset
        .ok_or("--dataset is required for a core-ln connection import (invoices, payments, forwards, channel-moves, chain-moves, open-channels, closed-channels, wallet-outputs or transactions)")?;
    let dataset = cli_dataset.for_core_ln();
    let bytes = statement::read_bounded(&args.input)?;
    let mut engine = crate::book::open()?;
    let connection_id = selector::resolve_connection(&engine, &args.connection)?;
    let request = CoreLnJsonImportRequest {
        connection_id,
        dataset,
        network: args.network,
        bytes: &bytes,
    };
    let preview = engine.preview_core_ln_json(&request)?;
    if args.confirm.dry_run {
        return preview_output(&NodePreviewSummary {
            source: "core-ln-json",
            family: "Core Lightning",
            dataset: cli_dataset.as_str(),
            network: preview.network,
            records: preview.records,
            skipped: preview.skipped,
            review_rows: preview.review_rows,
            existing_snapshot_rows: preview.existing_snapshot_rows,
        });
    }
    confirm_snapshot_replace(
        args.confirm,
        connection_id,
        cli_dataset.as_str(),
        preview.existing_snapshot_rows,
    )?;
    let receipt = engine.import_core_ln_json(&request)?;
    receipt_output(&NodeReceiptSummary {
        source: "core-ln-json",
        family: "Core Lightning",
        dataset: cli_dataset.as_str(),
        network: receipt.network,
        changed: receipt.changed,
        records: receipt.records,
        skipped: receipt.skipped,
        review_rows: receipt.review_rows,
        chain_fill: None,
    })
}
