#![doc = r" Persists exact plugin exchange fills as typed columns."]

use std::collections::BTreeSet;

use clams_journal::plugin::PluginOutcome;
use clams_journal::trade::{
    ManagedTrade, ManagedTradeInput, TradeCharge, TradeChargeKind, TradeGranularity, TradeQuantity,
};
use clams_ledger::{Amount, AssetId, ConnectionId, Decimal, Timestamp};
use rusqlite::{Connection, Row, Transaction, params};

use super::{
    MAX_PLUGIN_PAGE_ROWS,
    keyed_page::{KeyedRows, read_keyed_page},
    plugin_charge_rows::{ChargeColumns, QuantityColumns, replace_charges, stamp_charges},
};
use crate::SqliteStorage;
use crate::api::StorageError;
use crate::codec::{
    asset_blob, column, connection_blob, decode_asset, decode_i128, decode_timestamp, i128_blob,
    map_sql_error,
};

#[doc = r" Precision of a BTC amount in satoshis with millisatoshi digits, as plugin transfers store it."]
pub(super) const MSAT_PRECISION: u8 = 3;

#[doc = r" Ensures the batch's exchange and transfer quantities still refer to live assets of the stated precision."]
pub(super) fn validate_assets<'a>(
    transaction: &Transaction<'_>,
    outcomes: impl IntoIterator<Item = &'a PluginOutcome>,
) -> Result<(), StorageError> {
    let mut quantities = BTreeSet::new();
    for outcome in outcomes {
        match outcome {
            PluginOutcome::Trade(trade) => {
                let facts = trade.facts();
                for quantity in [&facts.sold, &facts.bought]
                    .into_iter()
                    .chain(facts.charges.iter().map(|charge| &charge.quantity))
                {
                    let asset_id: AssetId =
                        quantity
                            .asset_id
                            .parse()
                            .map_err(StorageError::invalid_because(
                                "invalid plugin asset identity",
                            ))?;
                    quantities.insert((asset_blob(asset_id), quantity.precision));
                }
            }
            PluginOutcome::Transfer(transfer) => {
                let asset_id: AssetId =
                    transfer
                        .facts()
                        .asset_id
                        .parse()
                        .map_err(StorageError::invalid_because(
                            "invalid plugin transfer asset identity",
                        ))?;
                quantities.insert((asset_blob(asset_id), MSAT_PRECISION));
            }
            PluginOutcome::Activity(_) | PluginOutcome::ArchiveOnly => {}
        }
    }
    for (asset, precision) in quantities {
        let registered: bool = transaction
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM catalogue_assets WHERE id = ?1 AND deleted_revision IS NULL AND precision = ?2)")
            .and_then(|mut statement| statement.query_row(params![asset, precision], |row| row.get(0)))
            .map_err(|error| map_sql_error("checking a plugin trade asset", error))?;
        if !registered {
            let asset_id = decode_asset(&asset)?;
            return Err(StorageError::InvalidInput(format!(
                "plugin record requires live asset {asset_id} at precision {precision}; check the asset catalogue and sync again"
            )));
        }
    }
    Ok(())
}

const SELECT: &str = "SELECT provider_id, revision, trade_settled_at, trade_settled_nanos, \
    trade_sold_asset, trade_sold_amount, trade_sold_precision, \
    trade_bought_asset, trade_bought_amount, trade_bought_precision \
    FROM plugin_records";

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

fn encode_charges(charges: &[TradeCharge]) -> Result<Vec<ChargeColumns>, StorageError> {
    charges
        .iter()
        .map(|charge| {
            Ok(ChargeColumns {
                id: charge.id.clone(),
                kind: kind_code(charge.kind),
                quantity: QuantityColumns::try_from(&charge.quantity)?,
            })
        })
        .collect()
}

#[doc = r" Replaces the stored trade and its charges, stamping the provider record only when a trade fact changed."]
pub(super) fn replace(
    transaction: &Transaction<'_>,
    connection: ConnectionId,
    provider_id: &str,
    trade: &ManagedTrade,
    next_revision: i64,
) -> Result<usize, StorageError> {
    let facts = trade.facts();
    let settled_at = Timestamp::parse_from_rfc3339(&facts.settled_at).map_err(
        StorageError::invalid_because("invalid plugin trade settlement time"),
    )?;
    let sold = QuantityColumns::try_from(&facts.sold)?;
    let bought = QuantityColumns::try_from(&facts.bought)?;
    let charges = encode_charges(&facts.charges)?;
    let conn_blob = connection_blob(connection);
    let pid_bytes = provider_id.as_bytes();
    let changed_trade = transaction
        .prepare_cached(
            "UPDATE plugin_records SET \
             trade_settled_at = ?3, trade_settled_nanos = ?4, trade_sold_asset = ?5, trade_sold_amount = ?6, trade_sold_precision = ?7, \
             trade_bought_asset = ?8, trade_bought_amount = ?9, trade_bought_precision = ?10, revision = ?11 \
             WHERE connection_id = ?1 AND provider_id = ?2 AND \
             (trade_settled_at, trade_settled_nanos, trade_sold_asset, trade_sold_amount, trade_sold_precision, trade_bought_asset, trade_bought_amount, trade_bought_precision) \
             IS NOT (?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                conn_blob,
                pid_bytes,
                settled_at.timestamp(),
                settled_at.timestamp_subsec_nanos(),
                sold.asset,
                sold.amount,
                sold.precision,
                bought.asset,
                bought.amount,
                bought.precision,
                next_revision
            ])
        })
        .map_err(|error| map_sql_error("storing plugin exchange fill", error))?;
    let changed_charges = replace_charges(transaction, conn_blob, pid_bytes, &charges)?;
    stamp_charges(
        transaction,
        (conn_blob, pid_bytes, next_revision),
        changed_trade,
        changed_charges,
    )
}

const fn kind_code(kind: TradeChargeKind) -> i64 {
    match kind {
        TradeChargeKind::Fee => 0,
        TradeChargeKind::Rebate => 1,
    }
}

#[doc = r" Removes any trade facts of the record, keeping its charge rows, and stamps it when a trade was removed."]
pub(super) fn clear(
    transaction: &Transaction<'_>,
    connection: ConnectionId,
    provider_id: &str,
    next_revision: i64,
) -> Result<usize, StorageError> {
    let conn_blob = connection_blob(connection);
    let pid_bytes = provider_id.as_bytes();
    transaction
        .prepare_cached(
            "UPDATE plugin_records SET trade_settled_at = NULL, trade_settled_nanos = NULL, trade_sold_asset = NULL, trade_sold_amount = NULL, trade_sold_precision = NULL, \
             trade_bought_asset = NULL, trade_bought_amount = NULL, trade_bought_precision = NULL, revision = ?3 \
             WHERE connection_id = ?1 AND provider_id = ?2 AND trade_settled_at IS NOT NULL",
        )
        .and_then(|mut statement| statement.execute(params![conn_blob, pid_bytes, next_revision]))
        .map_err(|error| map_sql_error("clearing plugin exchange fill", error))
}

fn read_error(error: rusqlite::Error) -> StorageError {
    map_sql_error("reading plugin exchange fill", error)
}

fn quantity(row: &Row<'_>, start: usize) -> Result<TradeQuantity, StorageError> {
    let asset: Vec<u8> = row.get(start).map_err(read_error)?;
    let asset_id = decode_asset(&asset)?;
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

fn read_charges(
    connection: &Connection,
    connection_id: ConnectionId,
    provider_id: &[u8],
) -> Result<Vec<TradeCharge>, StorageError> {
    let mut statement = connection
        .prepare_cached(
            "SELECT charge_id, kind, asset, amount, precision FROM plugin_trade_charges \
             WHERE connection_id = ?1 AND provider_id = ?2 ORDER BY position",
        )
        .map_err(read_error)?;
    let mut rows = statement
        .query(params![connection_blob(connection_id), provider_id])
        .map_err(read_error)?;
    let mut charges = Vec::new();
    while let Some(row) = rows.next().map_err(read_error)? {
        let id: String = row.get(0).map_err(read_error)?;
        let kind = match row.get::<_, i64>(1).map_err(read_error)? {
            0 => TradeChargeKind::Fee,
            1 => TradeChargeKind::Rebate,
            other => {
                return Err(StorageError::Corruption(format!(
                    "invalid plugin trade charge kind {other}"
                )));
            }
        };
        charges.push(TradeCharge {
            id,
            kind,
            quantity: quantity(row, 2)?,
        });
    }
    Ok(charges)
}

fn decode(
    db: &Connection,
    row: &Row<'_>,
    connection: ConnectionId,
) -> Result<ManagedTrade, StorageError> {
    let provider_id: Vec<u8> = row.get(0).map_err(read_error)?;
    let charges = read_charges(db, connection, &provider_id)?;
    let source_id = String::from_utf8(provider_id).map_err(StorageError::corrupt_because(
        "plugin trade provider id is not UTF-8",
    ))?;
    let settled_at = decode_timestamp(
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
        charges,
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
            |row| decode(&self.connection, row, connection),
        )
    }
}
