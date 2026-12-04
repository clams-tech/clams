#![doc = r" Decoding of referenced metadata identities and retained catalogue records."]

use super::{
    AccountId, AssetId, ConnectionConfigurationRecord, ConnectionId, StorageError, Value,
    account_blob, asset_blob, checked_u64_length, connection_blob, map_sql_error, params_from_iter,
};
use crate::api::catalogue::{AccountRecord, AssetRecord};
use crate::catalogue::rows::{ACCOUNTS, ASSETS, CONFIGURATIONS, RecordTable};

pub(super) fn decode_bytes16(bytes: &[u8], kind: &'static str) -> Result<[u8; 16], StorageError> {
    <[u8; 16]>::try_from(bytes).map_err(|source| {
        StorageError::Corruption(format!(
            "invalid {kind} UUID in journal generation: {source}"
        ))
    })
}

pub(super) fn decode_account_id(bytes: &[u8]) -> Result<AccountId, StorageError> {
    AccountId::try_from_bytes(decode_bytes16(bytes, "account")?)
        .map_err(|error| StorageError::Corruption(format!("invalid account ID: {error}")))
}

pub(super) fn decode_asset_id(bytes: &[u8]) -> Result<AssetId, StorageError> {
    AssetId::try_from_bytes(decode_bytes16(bytes, "asset")?)
        .map_err(|error| StorageError::Corruption(format!("invalid asset ID: {error}")))
}

pub(super) fn decode_connection_id(bytes: &[u8]) -> Result<ConnectionId, StorageError> {
    ConnectionId::try_from_bytes(decode_bytes16(bytes, "connection")?)
        .map_err(|error| StorageError::Corruption(format!("invalid connection ID: {error}")))
}

pub(super) fn enforce_metadata_id_bound<T>(
    ids: Vec<T>,
    maximum: u64,
    resource: &'static str,
) -> Result<Vec<T>, StorageError> {
    let actual = checked_u64_length(ids.len(), "counting event metadata identities")?;
    if actual > maximum {
        return Err(StorageError::LimitExceeded {
            resource,
            maximum,
            actual,
        });
    }
    Ok(ids)
}

pub(super) fn load_account_catalogue_records(
    connection: &rusqlite::Connection,
    ids: &[AccountId],
) -> Result<Vec<AccountRecord>, StorageError> {
    let loaded = load_catalogue_records(
        connection,
        &ACCOUNTS,
        ids,
        |id| Value::Blob(account_blob(*id).to_vec()),
        "account",
    )?;
    Ok(loaded.into_iter().map(|(record, _)| record).collect())
}

pub(super) fn load_asset_catalogue_records(
    connection: &rusqlite::Connection,
    ids: &[AssetId],
) -> Result<Vec<AssetRecord>, StorageError> {
    let loaded = load_catalogue_records(
        connection,
        &ASSETS,
        ids,
        |id| Value::Blob(asset_blob(*id).to_vec()),
        "asset",
    )?;
    Ok(loaded.into_iter().map(|(record, _)| record).collect())
}

pub(super) fn load_connection_catalogue_records(
    connection: &rusqlite::Connection,
    ids: &[ConnectionId],
) -> Result<Vec<(ConnectionConfigurationRecord, bool)>, StorageError> {
    load_catalogue_records(
        connection,
        &CONFIGURATIONS,
        ids,
        |id| Value::Blob(connection_blob(*id).to_vec()),
        "connection",
    )
}

fn load_catalogue_records<K: std::fmt::Display, T>(
    connection: &rusqlite::Connection,
    table: &RecordTable<T>,
    ids: &[K],
    encode_key: fn(&K) -> Value,
    kind: &'static str,
) -> Result<Vec<(T, bool)>, StorageError> {
    let mut output = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(400) {
        let mut loaded = Vec::with_capacity(chunk.len());
        let requested = std::iter::repeat_n("(?,?)", chunk.len())
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "WITH requested(request_ordinal,request_id) AS (VALUES {requested}) \
             SELECT requested.request_ordinal,r.* FROM requested LEFT JOIN \
             (SELECT {},deleted_revision IS NOT NULL AS retired FROM {}) r ON r.id=requested.request_id \
             ORDER BY requested.request_ordinal",
            table.columns, table.table
        );
        let mut values = Vec::with_capacity(chunk.len().saturating_mul(2));
        for (ordinal, id) in chunk.iter().enumerate() {
            let ordinal = i64::try_from(ordinal).map_err(|error| {
                StorageError::backend("encoding report metadata ordinal", error)
            })?;
            values.push(Value::Integer(ordinal));
            values.push(encode_key(id));
        }
        let mut statement = connection
            .prepare(&sql)
            .map_err(|error| map_sql_error("preparing report catalogue metadata", error))?;
        let mut rows = statement
            .query(params_from_iter(values))
            .map_err(|error| map_sql_error("querying report catalogue metadata", error))?;
        while let Some(row) = rows
            .next()
            .map_err(|error| map_sql_error("reading report catalogue metadata", error))?
        {
            let ordinal = row.get::<_, usize>("request_ordinal").map_err(|error| {
                map_sql_error("reading report catalogue metadata ordinal", error)
            })?;
            let requested_id = chunk.get(ordinal).ok_or_else(|| {
                StorageError::Corruption(
                    "report catalogue metadata returned an invalid ordinal".to_owned(),
                )
            })?;
            let deleted = row
                .get::<_, Option<bool>>("retired")
                .map_err(|error| map_sql_error("reading report catalogue deletion state", error))?
                .ok_or_else(|| missing_catalogue_record(kind, requested_id))?;
            let record = (table.decode)(row).map_err(|error| {
                StorageError::Corruption(format!("historical {kind} metadata is invalid: {error}"))
            })?;
            loaded.push((record, deleted));
        }
        table.attach_children(
            connection,
            &mut loaded
                .iter_mut()
                .map(|(record, _)| record)
                .collect::<Vec<_>>(),
        )?;
        output.append(&mut loaded);
    }
    Ok(output)
}

#[doc = r" An unregistered asset is a missing dependency the user registers; any other missing kind is corruption."]
fn missing_catalogue_record(kind: &str, id: &impl std::fmt::Display) -> StorageError {
    if kind == "asset" {
        return StorageError::MissingDependency(format!(
            "journals reference asset {id}, which is not registered; restore a backup containing its asset definition, then run journals process"
        ));
    }
    StorageError::Corruption(format!(
        "journal generation references {kind} {id} without live or historical metadata"
    ))
}
