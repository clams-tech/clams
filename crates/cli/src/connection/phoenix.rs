#![doc = "CLI import of a Phoenix or phoenixd payment history statement with source corrections."]

use clams_core::phoenix::PhoenixStatementContext;
use clams_engine::{
    PhoenixStatementProducer, StandardPhoenixImportRequest, connections::UnregisteredBitcoinAsset,
};

use super::{now_millis, selector, statement};
use crate::{
    args::connection::import::ImportArgs,
    storage::{CliResult, Output},
};

pub(super) fn import(producer: PhoenixStatementProducer, args: &ImportArgs) -> CliResult<Output> {
    let (family, source) = match producer {
        PhoenixStatementProducer::Phoenixd => ("Phoenixd", "phoenixd-payment-history"),
        PhoenixStatementProducer::Phoenix | _ => ("Phoenix", "phoenix-payment-history"),
    };
    let corrections = args
        .corrections
        .iter()
        .map(|value| statement::correction(value))
        .collect::<Result<Vec<_>, _>>()?;
    let original = statement::read_bounded(&args.input)?;
    let imported_at_millis = now_millis()?;
    let mut engine = crate::book::open()?;
    let owned_connection = selector::resolve_connection(&engine, &args.connection)?;
    let read = engine.read()?;
    let context = PhoenixStatementContext {
        owned_connection,
        bitcoin_asset: read
            .native_bitcoin_asset()?
            .ok_or(UnregisteredBitcoinAsset)?,
        network: statement::network(&read, owned_connection, args.network.map(Into::into))?,
    };
    drop(read);
    let request =
        StandardPhoenixImportRequest::new(producer, imported_at_millis, original, context)
            .with_corrections(corrections);
    let receipt = engine.import_standard_phoenix_statement(&request)?;
    statement::import_output(family, source, imported_at_millis, &receipt)
}
