#![doc = "Dispatches a mapped CSV to its accounting owner and presents the prepared facts."]

use crate::args::connection::import::ImportArgs;
use crate::args::removal::ConfirmArgs;
use crate::connection::statement;
use crate::storage::{CliResult, Output, record_output};
use clams_core::phoenix::PhoenixStatementContext;
use clams_core::river::RiverStatementContext;
use clams_engine::{
    Engine, StandardCustomImportRequest, StandardPhoenixImportRequest, StandardRiverImportRequest,
};
use clams_source::csv_mapping::CsvMapping;
use clams_storage_sqlite::api::catalogue::ConnectionSettings;

#[doc = "Presents a preview as a row table, and under `--json` as the full preview with schema"]
#[doc = "`clams.connection-import-preview.v1`."]
pub(super) fn preview(value: impl serde::Serialize) -> CliResult<Output> {
    let mut value = serde_json::to_value(value)?;
    let rows = value
        .get("rows")
        .and_then(serde_json::Value::as_array)
        .map(|rows| rows.iter().map(super::preview::row).collect::<Vec<_>>())
        .unwrap_or_default();
    let reviews = rows
        .iter()
        .filter(|row| row.get(1).is_some_and(|result| result == "review"))
        .count();
    let message = format!(
        "{}\n\nPreview of {} rows, {reviews} needing review; nothing was imported. --json lists every mapped fact.",
        crate::table::listing(
            &["ROW", "RESULT", "DETAIL"],
            &rows,
            "The file has no data rows."
        ),
        rows.len()
    );
    if let Some(object) = value.as_object_mut() {
        object.insert(
            "schema".to_owned(),
            serde_json::Value::from("clams.connection-import-preview.v1"),
        );
    }
    record_output(message, value)
}

pub(super) fn river(
    engine: &mut Engine,
    source: StandardCustomImportRequest,
    mapping: &CsvMapping,
    inspect: bool,
) -> CliResult<Output> {
    let request = StandardRiverImportRequest {
        original: source.original,
        context: RiverStatementContext {
            owned_connection: source.context.owned_connection,
            network: source.context.network,
            bitcoin_asset: source.context.bitcoin_asset,
            trade: statement::usd_trade(&engine.read()?)?,
        },
        imported_at_millis: source.imported_at_millis,
        corrections: source.corrections,
    };
    if inspect {
        return preview(engine.preview_mapped_river_statement(&request, mapping)?);
    }
    let receipt = engine.import_mapped_river_statement(&request, mapping)?;
    statement::import_output(
        "Custom",
        "mapped-river",
        request.imported_at_millis,
        &receipt,
    )
}

pub(super) fn phoenix(
    engine: &mut Engine,
    source: StandardCustomImportRequest,
    mapping: &CsvMapping,
    inspect: bool,
) -> CliResult<Output> {
    let request = StandardPhoenixImportRequest {
        original: source.original,
        context: PhoenixStatementContext {
            owned_connection: source.context.owned_connection,
            network: source.context.network,
            bitcoin_asset: source.context.bitcoin_asset,
        },
        producer: clams_engine::PhoenixStatementProducer::Phoenix,
        imported_at_millis: source.imported_at_millis,
        corrections: source.corrections,
    };
    if inspect {
        return preview(engine.preview_mapped_phoenix_statement(&request, mapping)?);
    }
    let receipt = engine.import_mapped_phoenix_statement(&request, mapping)?;
    statement::import_output(
        "Custom",
        "mapped-phoenix",
        request.imported_at_millis,
        &receipt,
    )
}

pub(super) fn lightning(
    engine: &mut Engine,
    source: &StandardCustomImportRequest,
    mapping: &CsvMapping,
    confirm: ConfirmArgs,
) -> CliResult<Output> {
    if !source.corrections.is_empty() {
        return Err("Lightning node records use their native source IDs; omit --correction".into());
    }
    let request = clams_engine::LightningCsvImportRequest {
        connection_id: source.context.owned_connection,
        network: source.context.network,
        original: &source.original,
        mapping,
    };
    if confirm.dry_run {
        return preview(engine.preview_lightning_csv(&request)?);
    }
    if engine
        .read()?
        .has_lightning_csv_records(request.connection_id)?
    {
        crate::presentation::confirm_removal(
            confirm.into(),
            &format!(
                "replacing existing mapped Lightning records on connection {}",
                request.connection_id
            ),
        )?;
    }
    let receipt = engine.import_lightning_csv(&request)?;
    let next = receipt.changed.then_some("clams journals process");
    let message = if receipt.changed {
        format!(
            "Imported {} Lightning records with {} review rows; the file replaces this connection's mapped Lightning records\nNext: clams journals process",
            receipt.records, receipt.reviews
        )
    } else {
        "This Lightning file matches the records already imported; nothing changed".to_owned()
    };
    record_output(
        message,
        serde_json::json!({
            "schema": "clams.connection-import.v1",
            "source": "mapped-lightning",
            "history_coverage": "complete",
            "imported": receipt.changed,
            "records": receipt.records,
            "review_rows": receipt.reviews,
            "next_command": next,
        }),
    )
}

pub(super) fn onchain(
    engine: &mut Engine,
    source: &StandardCustomImportRequest,
    mapping: &CsvMapping,
    args: &ImportArgs,
) -> CliResult<Output> {
    let hydrate = hydration_source(engine, args.hydrate, source.context.owned_connection)?;
    let request = clams_engine::OnchainCsvRequest {
        connection_id: source.context.owned_connection,
        network: source.context.network,
        bytes: &source.original,
        now_millis: source.imported_at_millis,
        mapping,
        hydrate,
        corrections: &source.corrections,
    };
    if args.confirm.dry_run {
        return preview(engine.preview_onchain_csv(&request)?);
    }
    let receipt = engine.import_onchain_csv(&request)?;
    statement::import_output(
        "Onchain",
        "mapped-onchain",
        source.imported_at_millis,
        &receipt,
    )
}

#[doc = "The network an onchain CSV import into `connection` must use: the Bitcoin wallet's"]
#[doc = "configured network, or a Custom connection's statement network."]
pub(super) fn wallet_network(
    read: &clams_engine::EngineRead<'_>,
    connection: clams_ledger::ConnectionId,
) -> CliResult<bitcoin::Network> {
    Ok(bitcoin_wallet(read, connection)?.0)
}

fn bitcoin_wallet(
    read: &clams_engine::EngineRead<'_>,
    connection: clams_ledger::ConnectionId,
) -> CliResult<(bitcoin::Network, clams_ledger::OnchainSourceId)> {
    match settings(read, connection)? {
        Some(ConnectionSettings::BitcoinAddress(settings)) => {
            Ok((settings.network, settings.source_id))
        }
        Some(ConnectionSettings::BitcoinXpub(settings)) => Ok((settings.network, settings.source_id)),
        Some(ConnectionSettings::BitcoinDescriptor(settings)) => {
            Ok((settings.network, settings.source_id))
        }
        _ => Err("an onchain CSV imports into a configured Address, xpub or descriptor connection; pass that wallet as the connection argument".into()),
    }
}

fn settings(
    read: &clams_engine::EngineRead<'_>,
    connection: clams_ledger::ConnectionId,
) -> CliResult<Option<ConnectionSettings>> {
    Ok(read
        .connection_descriptor(connection)?
        .and_then(|descriptor| descriptor.configuration)
        .and_then(|record| record.configuration.settings))
}

fn hydration_source(
    engine: &Engine,
    hydrate: bool,
    connection: clams_ledger::ConnectionId,
) -> CliResult<Option<clams_ledger::OnchainSourceId>> {
    if !hydrate {
        return Ok(None);
    }
    let read = engine.read()?;
    let source = match settings(&read, connection)? {
        Some(ConnectionSettings::LiquidDescriptor(settings)) => settings.source_id,
        _ => bitcoin_wallet(&read, connection)?.1,
    };
    Ok(Some(source))
}

pub(super) fn liquid(
    engine: &mut Engine,
    args: &ImportArgs,
    connection_id: clams_ledger::ConnectionId,
    mapping: &CsvMapping,
    corrections: &[clams_engine::StatementEventCorrection],
    now_millis: i64,
) -> CliResult<Output> {
    if args.network.is_some() {
        return Err("a Liquid import uses the wallet's network; omit --network, or pass --liquid-genesis HASH for a first offline import off Liquid mainnet".into());
    }
    let network = args
        .liquid_genesis
        .as_deref()
        .map(str::parse)
        .transpose()
        .map_err(crate::failure::context(
            "--liquid-genesis must be a 64-digit Elements block hash",
        ))?
        .or(engine.read()?.liquid_csv_genesis(connection_id)?)
        .unwrap_or_else(clams_storage_sqlite::api::catalogue::liquid_mainnet_genesis);
    let bytes = statement::read_bounded(&args.input)?;
    let request = clams_engine::LiquidCsvRequest {
        connection_id,
        network,
        mapping,
        bytes: &bytes,
        now_millis,
        hydrate: hydration_source(engine, args.hydrate, connection_id)?,
        corrections,
    };
    if args.confirm.dry_run {
        return preview(engine.preview_liquid_csv(&request)?);
    }
    let receipt = engine.import_liquid_csv(&request)?;
    statement::import_output("Liquid", "mapped-liquid", now_millis, &receipt)
}
