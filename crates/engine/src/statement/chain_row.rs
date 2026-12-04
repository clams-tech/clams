#![doc = "Parses shared confirmation fields and retains source coordinates for mapped chain statements."]

use clams_source::csv_mapping::{CsvRow, CsvRows};
use serde::{Deserialize, Serialize};
use std::{fmt::Display, str::FromStr};

pub(crate) fn decode<T, F, R>(
    csv: &CsvRows<'_>,
    chain: &str,
    facts: impl Fn(&CsvRow<'_>, T) -> Result<(T, F), String>,
    row_from: impl Fn(CsvRow<'_>, Option<T>, Result<F, String>) -> R,
) -> Vec<R>
where
    T: Copy + FromStr,
    T::Err: Display,
{
    csv.rows()
        .map(|row| {
            let identity = identity::<T>(&row, chain);
            let txid = identity.iter().next().copied();
            let parsed = identity.and_then(|txid| {
                if row.has_expected_field_count() {
                    facts(&row, txid)
                } else {
                    Err("row has a different number of fields from its CSV header".into())
                }
            });
            match parsed {
                Ok((canonical, facts)) => row_from(row, Some(canonical), Ok(facts)),
                Err(reason) => row_from(row, txid, Err(reason)),
            }
        })
        .collect()
}

fn identity<T: FromStr>(row: &CsvRow<'_>, chain: &str) -> Result<T, String>
where
    T::Err: Display,
{
    field(row, "txid")
        .ok_or_else(|| format!("map a valid {chain} transaction ID"))?
        .parse::<T>()
        .map_err(|error| format!("invalid {chain} transaction ID: {error}"))
}

pub(crate) fn field<'a>(row: &'a CsvRow<'_>, name: &str) -> Option<&'a str> {
    row.field(name).filter(|value| !value.is_empty())
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Block {
    pub(crate) hash: bitcoin::BlockHash,
    pub(crate) height: u32,
    pub(crate) time: u32,
}

pub(crate) fn block(row: &CsvRow<'_>) -> Result<Option<Block>, String> {
    match (
        field(row, "block_hash"),
        field(row, "block_height"),
        field(row, "block_time"),
    ) {
        (None, None, None) => Ok(None),
        (Some(hash), Some(height), Some(time)) => Ok(Some(Block {
            hash: hash
                .parse()
                .map_err(|error| format!("invalid block_hash: {error}"))?,
            height: height
                .parse()
                .map_err(|error| format!("block_height must be an unsigned integer: {error}"))?,
            time: time
                .parse()
                .map_err(|error| format!("block_time must be Unix seconds: {error}"))?,
        })),
        _ => Err("map block_hash, block_height and block_time together".into()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OriginalRow {
    pub(crate) row_number: u64,
    pub(crate) byte_start: u64,
    pub(crate) byte_end: u64,
    pub(crate) txid: Option<bitcoin::Txid>,
    pub(crate) review: Option<String>,
}

pub(crate) fn evidence_binding(value: &impl Serialize) -> Result<String, serde_json::Error> {
    use sha2::{Digest as _, Sha256};
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(value)?)))
}

#[doc = "Why a mapped Bitcoin or Liquid statement could not be imported."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum ChainCsvError {
    #[doc = "The mapping or input could not be decoded."]
    #[error("chain CSV could not be decoded: {0}")]
    Decode(#[from] clams_source::csv_mapping::CsvMappingDecodeError),
    #[doc = "The wallet, selected source or correction was invalid."]
    #[error("{0}")]
    Invalid(&'static str),
    #[doc = "The mapping exceeds the durable statement bounds."]
    #[error("chain CSV mapping could not be retained: {0}")]
    Mapping(#[from] crate::BoundedEncodeError),
    #[doc = "A statement row could not be encoded."]
    #[error("chain CSV row could not be retained: {0}")]
    Encoding(#[from] serde_json::Error),
    #[doc = "The selected provider could not supply the requested facts."]
    #[error("chain CSV hydration failed: {0}")]
    Hydration(#[source] crate::CauseSource),
    #[doc = "The configured wallet or archive could not be read or written."]
    #[error("chain CSV storage failed: {0}")]
    Storage(#[from] clams_storage_sqlite::api::StorageError),
}

impl ChainCsvError {
    pub(crate) fn hydrate(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::Hydration(crate::CauseSource::new(error))
    }
}
