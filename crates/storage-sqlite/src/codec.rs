#![doc = r" Column codecs shared by every table: identity blobs, timestamps, i128 blobs and SQLite error mapping."]

use crate::api::{ConnectionKind, StorageError};
use clams_ledger::{AccountId, AssetId, ConnectionId, DateTime, Utc, Uuid};
use rusqlite::{Error, ErrorCode, types::Type};

pub(crate) fn map_sql_error(operation: &'static str, error: Error) -> StorageError {
    if let Error::SqliteFailure(failure, _) = &error
        && matches!(
            failure.code,
            ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked
        )
    {
        return StorageError::Busy { operation };
    }
    StorageError::backend(operation, error)
}

pub(crate) const fn connection_blob(connection: ConnectionId) -> [u8; 16] {
    *connection.into_uuid().as_bytes()
}

pub(crate) fn decode_connection(bytes: &[u8]) -> Result<ConnectionId, StorageError> {
    let uuid = clams_ledger::Uuid::from_slice(bytes)
        .map_err(|error| StorageError::Corruption(format!("invalid connection UUID: {error}")))?;
    ConnectionId::try_from(uuid)
        .map_err(|error| StorageError::Corruption(format!("invalid connection identity: {error}")))
}

pub(crate) fn decode_connection_kind(value: &str) -> Result<ConnectionKind, StorageError> {
    value.parse().map_err(StorageError::corrupt_because(
        "unknown connection kind in storage",
    ))
}

pub(crate) const fn account_blob(account: AccountId) -> [u8; 16] {
    *account.into_uuid().as_bytes()
}

pub(crate) const fn asset_blob(asset: AssetId) -> [u8; 16] {
    *asset.into_uuid().as_bytes()
}

pub(crate) fn decode_account(bytes: &[u8]) -> Result<AccountId, StorageError> {
    let uuid = Uuid::from_slice(bytes)
        .map_err(|error| StorageError::Corruption(format!("invalid account UUID: {error}")))?;
    AccountId::try_from(uuid)
        .map_err(|error| StorageError::Corruption(format!("invalid account identity: {error}")))
}

pub(crate) const fn i128_blob(value: i128) -> [u8; 16] {
    value.to_be_bytes()
}

pub(crate) fn decode_i128(bytes: &[u8], field: &str) -> Result<i128, StorageError> {
    let encoded: [u8; 16] = bytes.try_into().map_err(|source| {
        StorageError::Corruption(format!(
            "{field} must be encoded as exactly 16 bytes: {source}"
        ))
    })?;
    Ok(i128::from_be_bytes(encoded))
}

pub(crate) fn decode_datetime(
    seconds: i64,
    nanos: u32,
    field: &str,
) -> Result<DateTime<Utc>, StorageError> {
    DateTime::from_timestamp(seconds, nanos)
        .ok_or_else(|| StorageError::Corruption(format!("invalid {field} timestamp")))
}

#[doc = "Lowercase hexadecimal text of `bytes`."]
pub(crate) fn hex_lower(bytes: impl AsRef<[u8]>) -> String {
    const DIGITS: [char; 16] = [
        '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f',
    ];
    let bytes = bytes.as_ref();
    let mut output = String::with_capacity(bytes.len().saturating_mul(2));
    for &byte in bytes {
        if let Some(&high) = DIGITS.get(usize::from(byte >> 4)) {
            output.push(high);
        }
        if let Some(&low) = DIGITS.get(usize::from(byte & 0x0f)) {
            output.push(low);
        }
    }
    output
}

#[doc = "One-based SQL placeholder number for the parameter that follows `bound` already-bound values."]
pub(crate) const fn next_placeholder(bound: usize) -> usize {
    bound.saturating_add(1)
}

#[doc = "Column index `delta` places after `base`; an index past the end of the row saturates to one `SQLite` rejects as out of range."]
pub(crate) const fn column(base: usize, delta: usize) -> usize {
    base.saturating_add(delta)
}

pub(crate) fn to_from_sql(error: impl std::error::Error + Send + Sync + 'static) -> Error {
    Error::FromSqlConversionFailure(0, Type::Blob, Box::new(error))
}

pub(crate) fn coverage_name(value: clams_journal::artifact::ArtifactCoverage) -> String {
    value.to_string()
}

pub(crate) fn decode_coverage(
    value: &str,
) -> rusqlite::Result<clams_journal::artifact::ArtifactCoverage> {
    match value {
        "complete" => Ok(clams_journal::artifact::ArtifactCoverage::Complete),
        "partial" => Ok(clams_journal::artifact::ArtifactCoverage::Partial),
        "unknown" => Ok(clams_journal::artifact::ArtifactCoverage::Unknown),
        _ => Err(to_from_sql(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "invalid journal generation coverage",
        ))),
    }
}

pub(crate) fn with_limit<'a>(
    key: &[&'a dyn rusqlite::ToSql],
    limit: &'a dyn rusqlite::ToSql,
) -> Vec<&'a dyn rusqlite::ToSql> {
    let mut parameters = key.to_vec();
    parameters.push(limit);
    parameters
}

#[doc = "Maximum keys bound per query, below SQLite's default variable limit."]
pub(crate) const SQLITE_VARIABLE_CHUNK: usize = 900;

#[doc = "Comma-separated anonymous SQL parameters for a nonempty batch of keys."]
pub(crate) fn placeholders(count: usize) -> String {
    std::iter::repeat_n("?", count)
        .collect::<Vec<_>>()
        .join(",")
}
