#![doc = "Conversion between rate domain types and their stored record forms."]

use clams_rates::{BatchKind, Granularity, ModelError, Rate, RateBatch, Source, UtcHour};
use clams_storage_sqlite::api::rates::{
    ExchangeRateRecord, RateBatchKindRecord, RateBatchRecord, RateGranularityRecord,
    RateSourceRecord,
};

const fn granularity_record(value: Granularity) -> RateGranularityRecord {
    match value {
        Granularity::Hour => RateGranularityRecord::Hour,
        Granularity::Day => RateGranularityRecord::Day,
    }
}

const fn granularity(value: RateGranularityRecord) -> Granularity {
    match value {
        RateGranularityRecord::Hour => Granularity::Hour,
        RateGranularityRecord::Day => Granularity::Day,
    }
}

const fn source_record(value: Source) -> RateSourceRecord {
    match value {
        Source::Bitstamp => RateSourceRecord::Bitstamp,
        Source::CoinCodex => RateSourceRecord::CoinCodex,
        Source::BitstampFred => RateSourceRecord::BitstampFred,
        Source::CoinCodexFred => RateSourceRecord::CoinCodexFred,
    }
}

const fn source(value: RateSourceRecord) -> Source {
    match value {
        RateSourceRecord::Bitstamp => Source::Bitstamp,
        RateSourceRecord::CoinCodex => Source::CoinCodex,
        RateSourceRecord::BitstampFred => Source::BitstampFred,
        RateSourceRecord::CoinCodexFred => Source::CoinCodexFred,
    }
}

fn rate_record(rate: &Rate) -> ExchangeRateRecord {
    ExchangeRateRecord {
        at_unix_seconds: rate.at().unix_seconds(),
        price: rate.price(),
        granularity: granularity_record(rate.granularity()),
        source: source_record(rate.source()),
    }
}

pub(super) fn rate_from_record(record: &ExchangeRateRecord) -> Result<Rate, ModelError> {
    Rate::new(
        UtcHour::from_unix_seconds(record.at_unix_seconds)?,
        record.price,
        granularity(record.granularity),
        source(record.source),
    )
}

pub(super) fn batch_record(batch: &RateBatch) -> RateBatchRecord {
    RateBatchRecord {
        pair: batch.pair().to_string(),
        kind: match batch.kind() {
            BatchKind::Archive => RateBatchKindRecord::Archive,
            BatchKind::Recent => RateBatchKindRecord::Recent,
        },
        rates: batch.rates().iter().map(rate_record).collect(),
    }
}
