#![doc = r" Import of River statements."]

use super::{now_millis, selector, statement};
use crate::{
    args::connection::import::ImportArgs,
    storage::{CliResult, Output},
};
use clams_core::river::RiverStatementContext;
use clams_engine::{StandardRiverImportRequest, connections::UnregisteredBitcoinAsset};

pub(super) fn import(args: &ImportArgs) -> CliResult<Output> {
    let corrections = args
        .corrections
        .iter()
        .map(|value| statement::correction(value))
        .collect::<Result<Vec<_>, _>>()?;
    let original = statement::read_bounded(&args.input)?;
    let imported_at_millis = now_millis()?;
    let mut engine = crate::book::open()?;
    let connection = selector::resolve_connection(&engine, &args.connection)?;
    let bitcoin_asset = engine
        .read()?
        .native_bitcoin_asset()?
        .ok_or(UnregisteredBitcoinAsset)?;
    let trade = statement::usd_trade(&engine.read()?)?;
    let context = RiverStatementContext {
        owned_connection: connection,
        bitcoin_asset,
        network: bitcoin::Network::Bitcoin,
        trade,
    };
    let request = StandardRiverImportRequest::new(imported_at_millis, original, context)
        .with_corrections(corrections);
    let receipt = engine.import_standard_river_statement(&request)?;
    statement::import_output(
        "River",
        "river-account-activity",
        imported_at_millis,
        &receipt,
    )
}
