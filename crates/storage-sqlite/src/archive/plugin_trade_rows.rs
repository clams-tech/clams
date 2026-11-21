#![doc = r" Persists exact plugin exchange fills as typed columns on their provider record."]

use std::collections::BTreeSet;

use clams_journal::plugin::PluginOutcome;
use clams_journal::trade::{
    ManagedTrade, ManagedTradeInput, TradeCharge, TradeChargeKind, TradeGranularity, TradeQuantity,
};
use clams_ledger::{Amount, AssetId, ConnectionId, DateTime, Uuid};
use rusqlite::{Row, Transaction, params};
use rust_decimal::Decimal;

use super::{
    MAX_PLUGIN_PAGE_ROWS,
    keyed_page::{KeyedRows, read_keyed_page},
};
use crate::SqliteStorage;
use crate::api::StorageError;
use crate::codec::{
    asset_blob, column, connection_blob, decode_datetime, decode_i128, i128_blob, map_sql_error,
};

#[doc = r" Ensures the batch's exchange quantities still refer to live assets of the stated precision."]
pub(super) fn validate_assets<'a>(
    transaction: &Transaction<'_>,
    outcomes: impl IntoIterator<Item = &'a PluginOutcome>,
) -> Result<(), StorageError> {
    let mut quantities = BTreeSet::new();
    for outcome in outcomes {
        if let PluginOutcome::Trade(trade) = outcome {
            let facts = trade.facts();
            for quantity in [&facts.sold, &facts.bought]
                .into_iter()
                .chain(facts.charges.iter().map(|charge| &charge.quantity))
            {
                quantities.insert((quantity.asset_id.as_str(), quantity.precision));
            }
        }
    }
    for (asset, precision) in quantities {
        let registered: bool = transaction
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM catalogue_assets WHERE id = ?1 AND deleted_at IS NULL AND precision = ?2)")
            .and_then(|mut statement| statement.query_row(params![asset, precision], |row| row.get(0)))
            .map_err(|error| map_sql_error("checking a plugin trade asset", error))?;
        if !registered {
            return Err(StorageError::InvalidInput(format!(
                "plugin exchange fill requires live asset {asset} at precision {precision}; check the asset catalogue and sync again"
            )));
        }
    }
    Ok(())
}

const SELECT: &str = "SELECT provider_id, revision, trade_settled_at, trade_settled_nanos, \
    trade_sold_asset, trade_sold_amount, trade_sold_precision, \
    trade_bought_asset, trade_bought_amount, trade_bought_precision, \
    trade_charge_id, trade_charge_kind, trade_charge_asset, trade_charge_amount, trade_charge_precision \
    FROM plugin_records";

struct QuantityColumns {
    asset: [u8; 16],
    amount: [u8; 16],
    precision: u8,
}

impl TryFrom<&TradeQuantity> for QuantityColumns {
    type Error = StorageError;

    fn try_from(quantity: &TradeQuantity) -> Result<Self, Self::Error> {
        let asset = quantity
            .asset_id
            .parse::<AssetId>()
            .map_err(StorageError::invalid_because(
                "invalid asset in plugin trade",
            ))?;
        let amount = Amount::parse(&quantity.amount, quantity.precision).map_err(
            StorageError::invalid_because("invalid amount in plugin trade"),
        )?;
        Ok(Self {
            asset: asset_blob(asset),
            amount: i128_blob(amount.value().mantissa()),
            precision: quantity.precision,
        })
    }
}

#[doc = r" Replaces the stored trade and stamps the provider record only when a trade fact changed."]
pub(super) fn replace(
    transaction: &Transaction<'_>,
    connection: ConnectionId,
    provider_id: &str,
    trade: &ManagedTrade,
) -> Result<usize, StorageError> {
    let facts = trade.facts();
    let settled_at = DateTime::parse_from_rfc3339(&facts.settled_at).map_err(
        StorageError::invalid_because("invalid plugin trade settlement time"),
    )?;
    let sold = QuantityColumns::try_from(&facts.sold)?;
    let bought = QuantityColumns::try_from(&facts.bought)?;
    let charge = facts.charges.first();
    let charge_quantity = charge
        .map(|charge| QuantityColumns::try_from(&charge.quantity))
        .transpose()?;
    transaction.prepare_cached(
        "UPDATE plugin_records SET \
         trade_settled_at = ?3, trade_settled_nanos = ?15, trade_sold_asset = ?4, trade_sold_amount = ?5, trade_sold_precision = ?6, \
         trade_bought_asset = ?7, trade_bought_amount = ?8, trade_bought_precision = ?9, \
         trade_charge_id = ?10, trade_charge_kind = ?11, trade_charge_asset = ?12, trade_charge_amount = ?13, trade_charge_precision = ?14, \
         revision = (SELECT data_revision + 1 FROM root_state WHERE singleton = 1) \
         WHERE connection_id = ?1 AND provider_id = ?2 AND \
         (trade_settled_at, trade_settled_nanos, trade_sold_asset, trade_sold_amount, trade_sold_precision, trade_bought_asset, trade_bought_amount, trade_bought_precision, \
          trade_charge_id, trade_charge_kind, trade_charge_asset, trade_charge_amount, trade_charge_precision) \
         IS NOT (?3, ?15, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)"
    ).and_then(|mut statement| statement.execute(params![
        connection_blob(connection), provider_id.as_bytes(), settled_at.timestamp(),
        sold.asset, sold.amount, sold.precision, bought.asset, bought.amount, bought.precision,
        charge.map(|charge| charge.id.as_str()), charge.map(|charge| kind_code(charge.kind)),
        charge_quantity.as_ref().map(|value| value.asset), charge_quantity.as_ref().map(|value| value.amount),
        charge_quantity.as_ref().map(|value| value.precision), settled_at.timestamp_subsec_nanos()
    ])).map_err(|error| map_sql_error("storing plugin exchange fill", error))
}

const fn kind_code(kind: TradeChargeKind) -> i64 {
    match kind {
        TradeChargeKind::Fee => 0,
        TradeChargeKind::Rebate => 1,
    }
}

#[doc = r" Removes any trade facts of the record and stamps it when a trade was removed."]
pub(super) fn clear(
    transaction: &Transaction<'_>,
    connection: ConnectionId,
    provider_id: &str,
) -> Result<usize, StorageError> {
    transaction.prepare_cached(
        "UPDATE plugin_records SET trade_settled_at = NULL, trade_settled_nanos = NULL, trade_sold_asset = NULL, trade_sold_amount = NULL, trade_sold_precision = NULL, \
         trade_bought_asset = NULL, trade_bought_amount = NULL, trade_bought_precision = NULL, \
         trade_charge_id = NULL, trade_charge_kind = NULL, trade_charge_asset = NULL, trade_charge_amount = NULL, trade_charge_precision = NULL, \
         revision = (SELECT data_revision + 1 FROM root_state WHERE singleton = 1) \
         WHERE connection_id = ?1 AND provider_id = ?2 AND trade_settled_at IS NOT NULL"
    ).and_then(|mut statement| statement.execute(params![connection_blob(connection), provider_id.as_bytes()]))
    .map_err(|error| map_sql_error("clearing plugin exchange fill", error))
}

fn read_error(error: rusqlite::Error) -> StorageError {
    map_sql_error("reading plugin exchange fill", error)
}

fn quantity(row: &Row<'_>, start: usize) -> Result<TradeQuantity, StorageError> {
    let asset: Vec<u8> = row.get(start).map_err(read_error)?;
    let asset_id = Uuid::from_slice(&asset)
        .map_err(StorageError::corrupt_because("invalid plugin trade asset"))?;
    let amount: Vec<u8> = row.get(column(start, 1)).map_err(read_error)?;
    let mantissa = decode_i128(&amount, "plugin trade amount")?;
    let precision: u8 = row.get(column(start, 2)).map_err(read_error)?;
    let amount = Decimal::try_from_i128_with_scale(mantissa, u32::from(precision))
        .map_err(StorageError::corrupt_because("invalid plugin trade amount"))?;
    Ok(TradeQuantity {
        asset_id: asset_id.to_string(),
        amount: amount.to_string(),
        precision,
    })
}

fn charges(row: &Row<'_>) -> Result<Vec<TradeCharge>, StorageError> {
    let Some(id) = row.get::<_, Option<String>>(10).map_err(read_error)? else {
        return Ok(Vec::new());
    };
    let kind = match row.get::<_, i64>(11).map_err(read_error)? {
        0 => TradeChargeKind::Fee,
        1 => TradeChargeKind::Rebate,
        other => {
            return Err(StorageError::Corruption(format!(
                "invalid plugin trade charge kind {other}"
            )));
        }
    };
    Ok(vec![TradeCharge {
        id,
        kind,
        quantity: quantity(row, 12)?,
    }])
}

fn decode(row: &Row<'_>, connection: ConnectionId) -> Result<ManagedTrade, StorageError> {
    let provider_id: Vec<u8> = row.get(0).map_err(read_error)?;
    let source_id = String::from_utf8(provider_id).map_err(StorageError::corrupt_because(
        "plugin trade provider id is not UTF-8",
    ))?;
    let settled_at = decode_datetime(
        row.get(2).map_err(read_error)?,
        row.get(3).map_err(read_error)?,
        "plugin trade",
    )?;
    ManagedTrade::try_from(ManagedTradeInput {
        source_id,
        wallet_id: connection.to_string(),
        revision: row.get(1).map_err(read_error)?,
        settled_at: settled_at.to_rfc3339(),
        granularity: TradeGranularity::IndividualFill,
        sold: quantity(row, 4)?,
        bought: quantity(row, 7)?,
        charges: charges(row)?,
    })
    .map_err(StorageError::corrupt_because(
        "invalid stored plugin exchange fill",
    ))
}

impl SqliteStorage {
    #[doc = r" Reads a bounded page of one connection's stored exchange fills in provider id order."]
    #[doc = r" # Errors"]
    #[doc = r" Fails on an invalid page bound, storage failure or invalid retained facts."]
    pub fn plugin_trades_page(
        &self,
        connection: ConnectionId,
        after: Option<&str>,
    ) -> Result<Vec<ManagedTrade>, StorageError> {
        read_keyed_page(
            &self.connection,
            (SELECT, KeyedRows::Trades),
            (connection, after.map(str::as_bytes), MAX_PLUGIN_PAGE_ROWS),
            MAX_PLUGIN_PAGE_ROWS,
            |row| decode(row, connection),
        )
    }
}
