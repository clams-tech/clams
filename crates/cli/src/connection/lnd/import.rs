#![doc = "Offline import and preview of raw LND JSON exports."]

use clams_engine::LocalEngine;
use clams_engine::connections::LndJsonImportRequest;
use clams_ledger::{ConnectionId, OnchainSourceId};
use clams_storage_sqlite::api::catalogue::ConnectionSettings;

use super::super::import::node_output::{
    NodePreviewSummary, NodeReceiptSummary, confirm_snapshot_replace, preview_output,
    receipt_output,
};
use super::super::{config_file, selector, statement};
use crate::args::connection::import::ImportArgs;
use crate::storage::{CliResult, Output};

pub(in crate::connection) fn import(args: &ImportArgs) -> CliResult<Output> {
    let cli_dataset = args
        .dataset
        .ok_or("--dataset is required for an lnd connection import (invoices, payments, forwards, open-channels, closed-channels or transactions)")?;
    let dataset = cli_dataset.for_lnd()?;
    let bytes = statement::read_bounded(&args.input)?;
    let mut engine = crate::book::open()?;
    let connection_id = selector::resolve_connection(&engine, &args.connection)?;
    let hydrate = resolve_hydrate(&engine, connection_id, args)?;
    let request = LndJsonImportRequest {
        connection_id,
        dataset,
        network: args.network,
        bytes: &bytes,
        hydrate,
    };
    let preview = engine.preview_lnd_json(&request)?;
    if args.confirm.dry_run {
        return preview_output(&NodePreviewSummary {
            source: "lnd-json",
            family: "LND",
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
    let receipt = engine.import_lnd_json(&request)?;
    let chain_fill = receipt
        .chain_fill_requested
        .zip(receipt.chain_fill_committed);
    receipt_output(&NodeReceiptSummary {
        source: "lnd-json",
        family: "LND",
        dataset: cli_dataset.as_str(),
        network: receipt.network,
        changed: receipt.changed,
        records: receipt.records,
        skipped: receipt.skipped,
        review_rows: receipt.review_rows,
        chain_fill,
    })
}

fn resolve_hydrate(
    engine: &LocalEngine,
    connection_id: ConnectionId,
    args: &ImportArgs,
) -> CliResult<Option<OnchainSourceId>> {
    if !args.hydrate {
        return Ok(None);
    }
    if let Some(selector) = args.source.as_deref() {
        return Ok(Some(config_file::node_source_flag(
            engine,
            Some(selector),
            "--source",
        )?));
    }
    let configured = engine
        .read()?
        .connection_descriptor(connection_id)?
        .and_then(|descriptor| descriptor.configuration)
        .and_then(|record| {
            if let Some(ConnectionSettings::Lnd(settings)) = record.configuration.settings {
                Some(settings.onchain_source_id)
            } else {
                None
            }
        });
    if let Some(source_id) = configured {
        return Ok(Some(source_id));
    }
    Ok(Some(config_file::node_source_flag(
        engine, None, "--source",
    )?))
}
