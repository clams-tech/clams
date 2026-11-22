#![doc = "Dispatches a mapped CSV to its accounting owner and presents the prepared facts."]

use crate::args::connection::custom::CustomImportArgs;
use crate::connection::statement;
use crate::storage::{CliResult, Output, record_output};
use clams_core::phoenix::PhoenixStatementContext;
use clams_core::river::{RiverStatementContext, RiverTradeContext};
use clams_engine::{
    Engine, StandardCustomImportRequest, StandardPhoenixImportRequest, StandardRiverImportRequest,
};
use clams_source::csv_mapping::CsvMapping;

pub(super) fn preview(value: impl serde::Serialize) -> CliResult<Output> {
    let value = serde_json::to_value(value)?;
    record_output(serde_json::to_string_pretty(&value)?, value)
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
            trade: source.context.trade.map(|trade| RiverTradeContext {
                usd_asset: trade.quote_asset,
            }),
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
    inspect: bool,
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
    if inspect {
        return preview(engine.preview_lightning_csv(&request)?);
    }
    let receipt = engine.import_lightning_csv(&request)?;
    record_output(
        format!("Imported {} Lightning records", receipt.records),
        receipt,
    )
}

pub(super) fn onchain(
    engine: &mut Engine,
    source: &StandardCustomImportRequest,
    mapping: &CsvMapping,
    args: &CustomImportArgs,
) -> CliResult<Output> {
    let hydrate = hydration_source(engine, args)?;
    let request = clams_engine::OnchainCsvRequest {
        connection_id: source.context.owned_connection,
        network: source.context.network,
        bytes: &source.original,
        now_millis: source.imported_at_millis,
        mapping,
        hydrate,
        corrections: &source.corrections,
    };
    if args.preview {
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

fn hydration_source(
    engine: &Engine,
    args: &CustomImportArgs,
) -> CliResult<Option<clams_ledger::OnchainSourceId>> {
    args.hydrate
        .as_deref()
        .map(|selector| {
            Ok::<_, Box<dyn std::error::Error>>(
                crate::onchain::selector::lookup(&engine.read()?, selector)?
                    .definition
                    .id,
            )
        })
        .transpose()
}

pub(super) fn liquid(
    engine: &mut Engine,
    args: &CustomImportArgs,
    connection_id: clams_ledger::ConnectionId,
    mapping: &CsvMapping,
    corrections: &[clams_engine::StatementEventCorrection],
    now_millis: i64,
) -> CliResult<Output> {
    if args.network.is_some() {
        return Err("use --liquid-genesis HASH for a Liquid wallet instead of --network".into());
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
        .ok_or("supply --liquid-genesis HASH for the first offline import")?;
    let bytes = statement::read_bounded(&args.input)?;
    let request = clams_engine::LiquidCsvRequest {
        connection_id,
        network,
        mapping,
        bytes: &bytes,
        now_millis,
        hydrate: hydration_source(engine, args)?,
        corrections,
    };
    if args.preview {
        return preview(engine.preview_liquid_csv(&request)?);
    }
    let receipt = engine.import_liquid_csv(&request)?;
    statement::import_output("Liquid", "mapped-liquid", now_millis, &receipt)
}
