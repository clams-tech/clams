#![doc = "CLI import of a Phoenix or phoenixd payment history statement with source corrections."]

use clams_core::phoenix::PhoenixStatementContext;
use clams_engine::{
    LocalEngine, LocalEngineFactory, PhoenixStatementProducer, StandardPhoenixImportRequest,
    connections::UnregisteredBitcoinAsset,
};

use super::{now_millis, selector, statement};
use crate::{
    args::connection::phoenix::PhoenixImportArgs,
    storage::{CliResult, Output},
};

pub(super) fn import(
    producer: PhoenixStatementProducer,
    args: &PhoenixImportArgs,
) -> CliResult<Output> {
    let (family, source) = match producer {
        PhoenixStatementProducer::Phoenix => ("Phoenix", "phoenix-payment-history"),
        PhoenixStatementProducer::Phoenixd => ("Phoenixd", "phoenixd-payment-history"),
    };
    let corrections = args
        .corrections
        .iter()
        .map(|value| statement::correction(value))
        .collect::<Result<Vec<_>, _>>()?;
    let original = statement::read_bounded(&args.input)?;
    let imported_at_millis = now_millis()?;
    let mut engine =
        LocalEngine::open_or_create(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let context = PhoenixStatementContext {
        owned_connection: selector::resolve_connection(&engine, &args.connection)?,
        bitcoin_asset: engine
            .read()?
            .native_bitcoin_asset()?
            .ok_or(UnregisteredBitcoinAsset)?,
        network: args.network,
    };
    let receipt = engine.import_standard_phoenix_statement(&StandardPhoenixImportRequest {
        producer,
        imported_at_millis,
        original,
        context,
        corrections,
    })?;
    statement::import_output(family, source, imported_at_millis, &receipt)
}
