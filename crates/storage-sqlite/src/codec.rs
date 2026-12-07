#![doc = r" Column codecs shared by every table: identity blobs, timestamps, i128 blobs and SQLite error mapping."]

pub(crate) mod record_blob;
pub(crate) use record_blob::{decode_record_blob, encode_record_blob};

use crate::api::{ConnectionKind, RootId, StorageError, TransferLinkId};
use clams_ledger::{
    AccountId, AssetId, ConnectionId, OnchainSourceId, Timestamp, UuidId, UuidIdTag,
};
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

pub(crate) fn decode_uuid_id<Tag: UuidIdTag>(
    bytes: &[u8],
    kind: &'static str,
) -> Result<UuidId<Tag>, StorageError> {
    let encoded: [u8; 16] = bytes.try_into().map_err(|source| {
        StorageError::Corruption(format!("invalid {kind} UUID length: {source}"))
    })?;
    UuidId::try_from_bytes(encoded)
        .map_err(|error| StorageError::Corruption(format!("invalid {kind} identity: {error}")))
}

pub(crate) const fn connection_blob(connection: ConnectionId) -> [u8; 16] {
    connection.to_bytes()
}

pub(crate) fn decode_connection(bytes: &[u8]) -> Result<ConnectionId, StorageError> {
    decode_uuid_id(bytes, "connection")
}

pub(crate) fn decode_connection_kind(value: &str) -> Result<ConnectionKind, StorageError> {
    value.parse().map_err(StorageError::corrupt_because(
        "unknown connection kind in storage",
    ))
}

pub(crate) const fn account_blob(account: AccountId) -> [u8; 16] {
    account.to_bytes()
}

pub(crate) const fn asset_blob(asset: AssetId) -> [u8; 16] {
    asset.to_bytes()
}

pub(crate) fn decode_account(bytes: &[u8]) -> Result<AccountId, StorageError> {
    decode_uuid_id(bytes, "account")
}

pub(crate) fn decode_asset(bytes: &[u8]) -> Result<AssetId, StorageError> {
    decode_uuid_id(bytes, "asset")
}

pub(crate) const fn onchain_source_blob(source: OnchainSourceId) -> [u8; 16] {
    source.to_bytes()
}

pub(crate) fn decode_onchain_source(bytes: &[u8]) -> Result<OnchainSourceId, StorageError> {
    decode_uuid_id(bytes, "onchain source")
}

pub(crate) const fn root_id_blob(root_id: RootId) -> [u8; 16] {
    root_id.to_bytes()
}

pub(crate) fn decode_root_id(bytes: &[u8]) -> Result<RootId, StorageError> {
    decode_uuid_id(bytes, "root")
}

pub(crate) const fn transfer_link_blob(link: TransferLinkId) -> [u8; 16] {
    link.to_bytes()
}

pub(crate) fn decode_transfer_link(bytes: &[u8]) -> Result<TransferLinkId, StorageError> {
    decode_uuid_id(bytes, "transfer link")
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

pub(crate) fn decode_timestamp(
    seconds: i64,
    nanos: u32,
    field: &str,
) -> Result<Timestamp, StorageError> {
    Timestamp::from_timestamp(seconds, nanos)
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

#[doc = "Decodes lowercase or uppercase ASCII hexadecimal into bytes."]
pub(crate) fn hex_decode(text: &str) -> Result<Vec<u8>, StorageError> {
    if !text.len().is_multiple_of(2) {
        return Err(StorageError::Corruption(
            "stored hexadecimal string has odd length".to_owned(),
        ));
    }
    let mut output = Vec::with_capacity(text.len() / 2);
    for &[hi, lo] in text.as_bytes().as_chunks::<2>().0 {
        let nibble = |byte: u8| match byte {
            b'0'..=b'9' => Ok(byte.saturating_sub(b'0')),
            b'a'..=b'f' => Ok(byte.saturating_sub(b'a').saturating_add(10)),
            b'A'..=b'F' => Ok(byte.saturating_sub(b'A').saturating_add(10)),
            _ => Err(StorageError::Corruption(
                "stored hexadecimal string contains invalid digit".to_owned(),
            )),
        };
        output.push((nibble(hi)? << 4) | nibble(lo)?);
    }
    Ok(output)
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

#[doc = "Rounds a nonempty `IN (...)` batch size up to a small fixed bucket capped at `maximum` so `prepare_cached` reuses a bounded set of compiled statements."]
pub(crate) fn in_list_bucket(count: usize, maximum: usize) -> usize {
    const BUCKETS: [usize; 5] = [1, 8, 32, 128, 512];
    BUCKETS
        .into_iter()
        .find(|&bucket| bucket >= count && bucket <= maximum)
        .unwrap_or(maximum)
}

#[doc = "Iterates `items` padded to `bucket` by repeating its first element, preserving SQL `IN (...)` set semantics."]
pub(crate) fn pad_in_list<T>(items: &[T], bucket: usize) -> impl Iterator<Item = &T> {
    let pad = bucket.saturating_sub(items.len());
    items
        .iter()
        .chain(std::iter::repeat_n(items.first(), pad).flatten())
}
