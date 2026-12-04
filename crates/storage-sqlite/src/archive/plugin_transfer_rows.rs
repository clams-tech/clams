#![doc = r" Persists plugin BTC deposits and withdrawals as typed columns, with their fees as charge rows."]

use std::str::FromStr as _;

use bitcoin::Txid;
use bitcoin::hashes::{Hash as _, sha256};
use clams_journal::decisions::TransferLinkKey;
use clams_journal::transfer::{
    ManagedTransferEndpoint, ManagedTransferEndpointInput, TransferDirection, TransferFee,
};
use clams_ledger::{AssetId, ConnectionId, Timestamp};
use rusqlite::{Connection, Row, Transaction, params};

use super::{
    MAX_PLUGIN_PAGE_ROWS,
    keyed_page::{KeyedRows, read_keyed_page},
    plugin_charge_rows::{ChargeColumns, QuantityColumns, replace_charges, stamp_charges},
    plugin_trade_rows::MSAT_PRECISION,
};
use crate::SqliteStorage;
use crate::api::StorageError;
use crate::codec::{
    asset_blob, connection_blob, decode_asset, decode_i128, decode_timestamp, i128_blob,
    map_sql_error,
};

const SELECT: &str = "SELECT provider_id, revision, transfer_settled_at, transfer_settled_nanos, \
    transfer_direction, transfer_asset, transfer_principal_mantissa, transfer_principal_precision, \
    transfer_network, transfer_txid, transfer_payment_hash FROM plugin_records";

struct TransferColumns {
    settled_at: i64,
    settled_nanos: u32,
    direction: i64,
    asset: [u8; 16],
    principal_mantissa: [u8; 16],
    principal_precision: u8,
    network: String,
    txid: Option<[u8; 32]>,
    payment_hash: Option<[u8; 32]>,
}

impl TryFrom<&ManagedTransferEndpoint> for TransferColumns {
    type Error = StorageError;

    fn try_from(transfer: &ManagedTransferEndpoint) -> Result<Self, Self::Error> {
        let facts = transfer.facts();
        let settled_at = Timestamp::parse_from_rfc3339(&facts.settled_at).map_err(
            StorageError::invalid_because("invalid plugin transfer settlement time"),
        )?;
        let asset = facts
            .asset_id
            .parse::<AssetId>()
            .map_err(StorageError::invalid_because(
                "invalid plugin transfer asset",
            ))?;
        Ok(Self {
            settled_at: settled_at.timestamp(),
            settled_nanos: settled_at.timestamp_subsec_nanos(),
            direction: direction_code(facts.direction),
            asset: asset_blob(asset),
            principal_mantissa: i128_blob(i128::from(facts.principal_msat)),
            principal_precision: MSAT_PRECISION,
            network: facts.network.clone(),
            txid: transfer
                .txid()
                .map(|txid| {
                    Txid::from_str(txid).map(Txid::to_byte_array).map_err(
                        StorageError::invalid_because("invalid plugin transfer txid"),
                    )
                })
                .transpose()?,
            payment_hash: transfer
                .payment_hash()
                .map(|hash| {
                    sha256::Hash::from_str(hash)
                        .map(sha256::Hash::to_byte_array)
                        .map_err(StorageError::invalid_because(
                            "invalid plugin transfer payment hash",
                        ))
                })
                .transpose()?,
        })
    }
}

const fn direction_code(direction: TransferDirection) -> i64 {
    match direction {
        TransferDirection::Deposit => 0,
        TransferDirection::Withdrawal => 1,
    }
}

fn fee_columns(transfer: &ManagedTransferEndpoint, asset: [u8; 16]) -> Vec<ChargeColumns> {
    transfer
        .facts()
        .fees
        .iter()
        .map(|fee| ChargeColumns {
            id: fee.id.clone(),
            kind: 0,
            quantity: QuantityColumns {
                asset,
                amount: i128_blob(i128::from(fee.amount_msat)),
                precision: MSAT_PRECISION,
            },
        })
        .collect()
}

#[doc = r" Replaces the stored transfer and its fees, stamping the provider record only when a transfer fact changed."]
pub(super) fn replace(
    transaction: &Transaction<'_>,
    connection: ConnectionId,
    provider_id: &str,
    transfer: &ManagedTransferEndpoint,
    next_revision: i64,
) -> Result<usize, StorageError> {
    let columns = TransferColumns::try_from(transfer)?;
    let conn_blob = connection_blob(connection);
    let pid_bytes = provider_id.as_bytes();
    let changed_transfer = transaction
        .prepare_cached(
            "UPDATE plugin_records SET \
             transfer_settled_at = ?3, transfer_settled_nanos = ?4, transfer_direction = ?5, transfer_asset = ?6, \
             transfer_principal_mantissa = ?7, transfer_principal_precision = ?8, transfer_network = ?9, \
             transfer_txid = ?10, transfer_payment_hash = ?11, revision = ?12 \
             WHERE connection_id = ?1 AND provider_id = ?2 AND \
             (transfer_settled_at, transfer_settled_nanos, transfer_direction, transfer_asset, \
              transfer_principal_mantissa, transfer_principal_precision, transfer_network, transfer_txid, transfer_payment_hash) \
             IS NOT (?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                conn_blob,
                pid_bytes,
                columns.settled_at,
                columns.settled_nanos,
                columns.direction,
                columns.asset,
                columns.principal_mantissa,
                columns.principal_precision,
                columns.network,
                columns.txid,
                columns.payment_hash,
                next_revision
            ])
        })
        .map_err(|error| map_sql_error("storing plugin transfer", error))?;
    let fees = fee_columns(transfer, columns.asset);
    let changed_fees = replace_charges(transaction, conn_blob, pid_bytes, &fees)?;
    stamp_charges(
        transaction,
        (conn_blob, pid_bytes, next_revision),
        changed_transfer,
        changed_fees,
    )
}

#[doc = r" Removes any transfer facts of the record, keeping its charge rows, and stamps it when a transfer was removed."]
pub(super) fn clear(
    transaction: &Transaction<'_>,
    connection: ConnectionId,
    provider_id: &str,
    next_revision: i64,
) -> Result<usize, StorageError> {
    transaction
        .prepare_cached(
            "UPDATE plugin_records SET transfer_settled_at = NULL, transfer_settled_nanos = NULL, transfer_direction = NULL, \
             transfer_asset = NULL, transfer_principal_mantissa = NULL, transfer_principal_precision = NULL, transfer_network = NULL, \
             transfer_txid = NULL, transfer_payment_hash = NULL, revision = ?3 \
             WHERE connection_id = ?1 AND provider_id = ?2 AND transfer_settled_at IS NOT NULL",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                connection_blob(connection),
                provider_id.as_bytes(),
                next_revision
            ])
        })
        .map_err(|error| map_sql_error("clearing plugin transfer", error))
}

fn read_error(error: rusqlite::Error) -> StorageError {
    map_sql_error("reading plugin transfer", error)
}

fn read_fees(
    connection: &Connection,
    connection_id: ConnectionId,
    provider_id: &[u8],
) -> Result<Vec<TransferFee>, StorageError> {
    let mut statement = connection
        .prepare_cached(
            "SELECT charge_id, amount FROM plugin_trade_charges \
             WHERE connection_id = ?1 AND provider_id = ?2 AND kind = 0 AND precision = ?3 ORDER BY position",
        )
        .map_err(read_error)?;
    let mut rows = statement
        .query(params![
            connection_blob(connection_id),
            provider_id,
            MSAT_PRECISION
        ])
        .map_err(read_error)?;
    let mut fees = Vec::new();
    while let Some(row) = rows.next().map_err(read_error)? {
        let amount: Vec<u8> = row.get(1).map_err(read_error)?;
        fees.push(TransferFee {
            id: row.get(0).map_err(read_error)?,
            amount_msat: u64::try_from(decode_i128(&amount, "plugin transfer fee")?)
                .map_err(StorageError::corrupt_because("invalid plugin transfer fee"))?,
        });
    }
    Ok(fees)
}

fn hash_text<H: bitcoin::hashes::Hash + std::fmt::Display>(
    row: &Row<'_>,
    index: usize,
) -> Result<Option<String>, StorageError> {
    row.get::<_, Option<Vec<u8>>>(index)
        .map_err(read_error)?
        .map(|bytes| {
            H::from_slice(&bytes).map(|hash| hash.to_string()).map_err(
                StorageError::corrupt_because("invalid plugin transfer link"),
            )
        })
        .transpose()
}

fn decode(
    db: &Connection,
    row: &Row<'_>,
    connection: ConnectionId,
) -> Result<ManagedTransferEndpoint, StorageError> {
    let provider_id: Vec<u8> = row.get(0).map_err(read_error)?;
    let fees = read_fees(db, connection, &provider_id)?;
    let source_id = String::from_utf8(provider_id).map_err(StorageError::corrupt_because(
        "plugin transfer provider id is not UTF-8",
    ))?;
    let settled_at = decode_timestamp(
        row.get(2).map_err(read_error)?,
        row.get(3).map_err(read_error)?,
        "plugin transfer",
    )?;
    let direction = match row.get::<_, i64>(4).map_err(read_error)? {
        0 => TransferDirection::Deposit,
        1 => TransferDirection::Withdrawal,
        other => {
            return Err(StorageError::Corruption(format!(
                "invalid plugin transfer direction {other}"
            )));
        }
    };
    let asset: Vec<u8> = row.get(5).map_err(read_error)?;
    let principal_bytes: Vec<u8> = row.get(6).map_err(read_error)?;
    let principal_precision: u8 = row.get(7).map_err(read_error)?;
    if principal_precision != MSAT_PRECISION {
        return Err(StorageError::Corruption(format!(
            "unsupported plugin transfer principal precision {principal_precision}"
        )));
    }
    let principal_msat = u64::try_from(decode_i128(&principal_bytes, "plugin transfer principal")?)
        .map_err(StorageError::corrupt_because(
            "invalid plugin transfer principal",
        ))?;
    let network: String = row.get(8).map_err(read_error)?;
    ManagedTransferEndpoint::try_from(ManagedTransferEndpointInput {
        source_id,
        wallet_id: connection.to_string(),
        asset_id: decode_asset(&asset)?.to_string(),
        revision: row.get(1).map_err(read_error)?,
        network,
        settled_at: settled_at.to_rfc3339(),
        direction,
        principal_msat,
        fees,
        txid: hash_text::<Txid>(row, 9)?,
        payment_hash: hash_text::<sha256::Hash>(row, 10)?,
    })
    .map_err(StorageError::corrupt_because(
        "invalid stored plugin transfer",
    ))
}

impl SqliteStorage {
    #[doc = r" The `journals.link_key` values the connection's stored transfers settle under: one per transfer"]
    #[doc = r" that names a txid or a payment hash."]
    #[doc = r" # Errors"]
    #[doc = r" Fails on storage failure or invalid retained links."]
    pub fn plugin_transfer_link_keys(
        &self,
        connection: ConnectionId,
    ) -> Result<Vec<Vec<u8>>, StorageError> {
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT transfer_network, transfer_txid, transfer_payment_hash FROM plugin_records \
                 WHERE connection_id = ?1 AND transfer_settled_at IS NOT NULL \
                 AND (transfer_txid IS NOT NULL OR transfer_payment_hash IS NOT NULL) ORDER BY provider_id",
            )
            .map_err(read_error)?;
        let mut rows = statement
            .query(params![connection_blob(connection)])
            .map_err(read_error)?;
        let mut keys = Vec::new();
        while let Some(row) = rows.next().map_err(read_error)? {
            let network: String = row.get(0).map_err(read_error)?;
            let key = match (
                hash_text::<Txid>(row, 1)?,
                hash_text::<sha256::Hash>(row, 2)?,
            ) {
                (Some(txid), _) => TransferLinkKey::Txid {
                    network: &network,
                    txid: &txid,
                }
                .to_bytes(),
                (None, Some(hash)) => TransferLinkKey::PaymentHash {
                    network: &network,
                    hash: &hash,
                }
                .to_bytes(),
                (None, None) => continue,
            };
            keys.push(key);
        }
        Ok(keys)
    }

    #[doc = r" Reads a bounded page of one connection's stored BTC transfers in provider id order."]
    #[doc = r" # Errors"]
    #[doc = r" Fails on storage failure or invalid retained facts."]
    pub fn plugin_transfers_page(
        &self,
        connection: ConnectionId,
        after: Option<&str>,
    ) -> Result<Vec<ManagedTransferEndpoint>, StorageError> {
        read_keyed_page(
            &self.connection,
            (SELECT, KeyedRows::Transfers),
            (connection, after.map(str::as_bytes), MAX_PLUGIN_PAGE_ROWS),
            MAX_PLUGIN_PAGE_ROWS,
            |row| decode(&self.connection, row, connection),
        )
    }
}
