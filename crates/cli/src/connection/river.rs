#![doc = r" Import of River statements."]

use super::{now_millis, selector, statement};
use crate::{
    args::connection::RiverImportArgs,
    storage::{CliResult, Output},
};
use clams_core::river::{RiverStatementContext, RiverTradeContext};
use clams_engine::{
    LocalEngine, LocalEngineFactory, StandardRiverImportRequest,
    connections::UnregisteredBitcoinAsset,
};
use clams_ledger::AssetId;

pub(super) fn import(args: &RiverImportArgs) -> CliResult<Output> {
    let corrections = args
        .corrections
        .iter()
        .map(|value| statement::correction(value))
        .collect::<Result<Vec<_>, _>>()?;
    let original = statement::read_bounded(&args.input)?;
    let imported_at_millis = now_millis()?;
    let mut engine =
        LocalEngine::open_or_create(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let connection = selector::resolve_connection(&engine, &args.connection)?;
    let bitcoin_asset = engine
        .read()?
        .native_bitcoin_asset()?
        .ok_or(UnregisteredBitcoinAsset)?;
    let trade = trade_context(args, bitcoin_asset)?;
    let context = RiverStatementContext {
        owned_connection: connection,
        bitcoin_asset,
        network: bitcoin::Network::Bitcoin,
        trade,
    };
    let receipt = engine.import_standard_river_statement(&StandardRiverImportRequest {
        imported_at_millis,
        original,
        context,
        corrections,
    })?;
    statement::import_output(
        "River",
        "river-account-activity",
        imported_at_millis,
        &receipt,
    )
}

fn trade_context(
    args: &RiverImportArgs,
    bitcoin_asset: AssetId,
) -> CliResult<Option<RiverTradeContext>> {
    let Some(usd) = args.usd_asset.as_deref() else {
        return Ok(None);
    };
    let usd_asset: AssetId = usd.parse()?;
    if usd_asset == bitcoin_asset {
        return Err("--usd-asset must differ from the built-in BTC asset".into());
    }
    Ok(Some(RiverTradeContext { usd_asset }))
}
