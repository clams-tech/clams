#![doc = r" Column codecs for exchange rate granularity, source and batch kind."]

use std::str::FromStr;

use crate::api::StorageError;
use crate::api::rates::{
    ExchangeRateRecord, RateBatchKindRecord, RateGranularityRecord, RateSourceRecord,
};
use rust_decimal::Decimal;

use crate::codec::map_sql_error;

pub(super) const fn granularity_code(value: RateGranularityRecord) -> i64 {
    match value {
        RateGranularityRecord::Hour => 1,
        RateGranularityRecord::Day => 2,
    }
}

pub(super) fn source_text(value: &RateSourceRecord) -> &str {
    value.as_str()
}

pub(super) const fn is_archive(kind: RateBatchKindRecord) -> bool {
    matches!(kind, RateBatchKindRecord::Archive)
}

fn corrupt(message: &str) -> StorageError {
    StorageError::Corruption(message.to_owned())
}

fn decode_granularity(code: i64) -> Result<RateGranularityRecord, StorageError> {
    match code {
        1 => Ok(RateGranularityRecord::Hour),
        2 => Ok(RateGranularityRecord::Day),
        _ => Err(corrupt("unknown exchange rate granularity code")),
    }
}

fn decode_source(value: &str) -> Result<RateSourceRecord, StorageError> {
    RateSourceRecord::parse(value).map_err(|source| {
        StorageError::Corruption(format!(
            "unknown or malformed exchange rate source identifier: {source}"
        ))
    })
}

pub(super) fn decode_rate(
    at_unix_seconds: i64,
    price: &str,
    granularity: i64,
    source: &str,
) -> Result<ExchangeRateRecord, StorageError> {
    let price = Decimal::from_str(price)
        .map_err(|error| StorageError::backend("decoding stored exchange rate price", error))?;
    let record = ExchangeRateRecord {
        at_unix_seconds,
        price,
        granularity: decode_granularity(granularity)?,
        source: decode_source(source)?,
    };
    record
        .validate()
        .map_err(|error| StorageError::backend("validating stored exchange rate", error))?;
    Ok(record)
}

pub(super) fn sql(error: rusqlite::Error) -> StorageError {
    map_sql_error("accessing exchange rates", error)
}
