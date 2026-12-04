#![doc = "Resolves connection, network, quote-asset and hydration context for mapped imports."]

use crate::args::connection::import::ImportArgs;
use crate::connection::statement;
use crate::storage::CliResult;
use clams_core::custom::CustomStatementContext;
use clams_core::phoenix::PhoenixStatementContext;
use clams_core::river::RiverStatementContext;
use clams_engine::api::catalogue::ConnectionSettings;
use clams_engine::{Engine, connections::UnregisteredBitcoinAsset};
use clams_ledger::{ConnectionId, OnchainSourceId};
use clams_source::csv_mapping::{CsvMapping, StatementMapping};

use super::Target;

#[doc = "Resolves the accounting target for `owner` and `format` once before reading any files."]
pub(in crate::connection::custom) fn target(
    engine: &Engine,
    owner: ConnectionId,
    args: &ImportArgs,
    mapping_json: String,
    format: StatementMapping,
) -> CliResult<Target> {
    if let StatementMapping::Liquid(mapping) = format {
        return liquid(engine, owner, args, mapping);
    }
    let read = engine.read()?;
    let bitcoin_asset = read
        .native_bitcoin_asset()?
        .ok_or(UnregisteredBitcoinAsset)?;
    let network = if matches!(format, StatementMapping::Onchain(_)) {
        wallet_network(&read, owner)?
    } else {
        statement::network(&read, owner, args.network.map(Into::into))?
    };
    let usd_trade = if matches!(format, StatementMapping::River(_)) {
        statement::usd_trade(&read)?
    } else {
        None
    };
    drop(read);
    Ok(match format {
        StatementMapping::Custom(_) => Target::Custom {
            context: CustomStatementContext {
                owned_connection: owner,
                bitcoin_asset,
                network,
                trade: None,
                quote_assets: std::collections::BTreeMap::new(),
            },
            mapping_json,
        },
        StatementMapping::River(mapping) => Target::River {
            context: RiverStatementContext {
                owned_connection: owner,
                network,
                bitcoin_asset,
                trade: usd_trade,
            },
            mapping,
        },
        StatementMapping::Phoenix(mapping) => Target::Phoenix {
            context: PhoenixStatementContext {
                owned_connection: owner,
                network,
                bitcoin_asset,
            },
            mapping,
        },
        StatementMapping::Lightning(mapping) => Target::Lightning {
            connection_id: owner,
            network,
            mapping,
        },
        StatementMapping::Onchain(mapping) => Target::Onchain {
            connection_id: owner,
            network,
            mapping,
            hydrate: hydration_source(engine, args.hydrate, owner)?,
        },
        StatementMapping::Liquid(_) => {
            return Err("Liquid mapping was already resolved".into());
        }
    })
}

fn liquid(
    engine: &Engine,
    connection_id: ConnectionId,
    args: &ImportArgs,
    mapping: CsvMapping,
) -> CliResult<Target> {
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
        .unwrap_or_else(clams_engine::api::catalogue::liquid_mainnet_genesis);
    Ok(Target::Liquid {
        connection_id,
        genesis: network.to_string(),
        mapping,
        hydrate: hydration_source(engine, args.hydrate, connection_id)?,
    })
}

#[doc = "The network an onchain CSV import into `connection` must use: the Bitcoin wallet's"]
#[doc = "configured network, or a Custom connection's statement network."]
fn wallet_network(
    read: &clams_engine::EngineRead<'_>,
    connection: ConnectionId,
) -> CliResult<bitcoin::Network> {
    Ok(bitcoin_wallet(read, connection)?.0)
}

fn bitcoin_wallet(
    read: &clams_engine::EngineRead<'_>,
    connection: ConnectionId,
) -> CliResult<(bitcoin::Network, OnchainSourceId)> {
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
    connection: ConnectionId,
) -> CliResult<Option<ConnectionSettings>> {
    Ok(read
        .connection_descriptor(connection)?
        .and_then(|descriptor| descriptor.configuration)
        .and_then(|record| record.configuration.settings))
}

fn hydration_source(
    engine: &Engine,
    hydrate: bool,
    connection: ConnectionId,
) -> CliResult<Option<OnchainSourceId>> {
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
