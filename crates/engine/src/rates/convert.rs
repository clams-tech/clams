#![doc = "Conversion between rate domain types and their stored record forms."]

use super::RatesError;
use clams_rates::{BatchKind, Granularity, ModelError, Rate, RateBatch, Source, UtcHour};
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::rates::{
    ExchangeRateRecord, RateBatchKindRecord, RateBatchRecord, RateGranularityRecord,
    RateSourceRecord,
};

fn granularity_record(value: Granularity) -> Result<RateGranularityRecord, StorageError> {
    match value {
        Granularity::Hour => Ok(RateGranularityRecord::Hour),
        Granularity::Day => Ok(RateGranularityRecord::Day),
        _ => Err(StorageError::InvalidInput(
            "unsupported rate granularity".to_owned(),
        )),
    }
}

fn granularity(value: RateGranularityRecord) -> Result<Granularity, RatesError> {
    match value {
        RateGranularityRecord::Hour => Ok(Granularity::Hour),
        RateGranularityRecord::Day => Ok(Granularity::Day),
        _ => Err(RatesError::Storage(StorageError::Corruption(
            "unsupported stored rate granularity".to_owned(),
        ))),
    }
}

fn source_record(value: &Source) -> Result<RateSourceRecord, StorageError> {
    RateSourceRecord::parse(value.as_str()).map_err(Into::into)
}

fn source(value: &RateSourceRecord) -> Result<Source, ModelError> {
    Source::parse(value.as_str()).map_err(Into::into)
}

fn rate_record(rate: &Rate) -> Result<ExchangeRateRecord, StorageError> {
    Ok(ExchangeRateRecord {
        at_unix_seconds: rate.at().unix_seconds(),
        price: rate.price(),
        granularity: granularity_record(rate.granularity())?,
        source: source_record(rate.source())?,
    })
}

pub(super) fn rate_from_record(record: &ExchangeRateRecord) -> Result<Rate, RatesError> {
    Ok(Rate::new(
        UtcHour::from_unix_seconds(record.at_unix_seconds)?,
        record.price,
        granularity(record.granularity)?,
        source(&record.source)?,
    )?)
}

pub(super) fn batch_record(batch: &RateBatch) -> Result<RateBatchRecord, StorageError> {
    Ok(RateBatchRecord {
        pair: batch.pair().to_string(),
        kind: match batch.kind() {
            BatchKind::Archive => RateBatchKindRecord::Archive,
            BatchKind::Recent => RateBatchKindRecord::Recent,
            _ => {
                return Err(StorageError::InvalidInput(
                    "unsupported rate batch kind".to_owned(),
                ));
            }
        },
        rates: batch
            .rates()
            .iter()
            .map(rate_record)
            .collect::<Result<_, _>>()?,
        etag: batch.etag().map(str::to_owned),
    })
}
