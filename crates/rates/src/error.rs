#![doc = r" Rates model, archive parse and row error types."]
#[doc = "Violations of the validated domain types."]
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum ModelError {
    #[doc = "A fiat code was not one of [`crate::SUPPORTED_FIAT_CODES`]."]
    #[error("unsupported fiat currency code; use one of {codes}", codes = crate::SUPPORTED_FIAT_CODES.join(", "))]
    UnsupportedFiatCode,
    #[doc = "A pair was not `BTC-` followed by a fiat code."]
    #[error("invalid currency pair")]
    InvalidPair,
    #[doc = "A timestamp was not plain decimal Unix seconds."]
    #[error("malformed timestamp")]
    InvalidTimestamp,
    #[doc = "A timestamp had too many digits for Unix seconds."]
    #[error("timestamp is out of range")]
    TimestampOverflow(#[source] std::num::ParseIntError),
    #[doc = "A timestamp was not on a whole UTC hour."]
    #[error("timestamp is not aligned to a UTC hour")]
    UnalignedTimestamp,
    #[doc = "A timestamp was outside the supported 2009 to 2100 range."]
    #[error("timestamp is outside the supported range")]
    TimestampOutOfRange,
    #[doc = "A price was malformed, zero, or too precise."]
    #[error("invalid exchange-rate price")]
    InvalidPrice,
    #[doc = "A price was well formed but not representable as an exact decimal."]
    #[error("exchange-rate price is not representable")]
    UnrepresentablePrice(#[source] rust_decimal::Error),
    #[doc = "Batch rates were not strictly ascending by timestamp."]
    #[error("rates are not strictly ascending")]
    NotAscending,
    #[doc = "A recent-rate window was inverted or larger than the per-request bound."]
    #[error("invalid recent-rate window")]
    InvalidWindow,
    #[doc = "The observed sample count exceeded its integer representation."]
    #[error("daily rate sample count is not representable")]
    SampleCount(#[source] std::num::TryFromIntError),
}

#[doc = "Strict-parser rejections for archive and recent-rate payloads."]
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum ParseError {
    #[doc = "The payload exceeded the configured byte bound."]
    #[error("payload exceeds its byte limit")]
    TooLarge,
    #[doc = "The payload carried more rows than the bound allows."]
    #[error("payload exceeds its row limit")]
    TooManyRows,
    #[doc = "The payload was not valid UTF-8."]
    #[error("payload is not valid UTF-8")]
    Utf8(#[source] std::str::Utf8Error),
    #[doc = "The archive carried no rates."]
    #[error("archive contains no rates")]
    Empty,
    #[doc = "The header was not `timestamp,price,granularity,source`."]
    #[error("archive header is invalid")]
    Header,
    #[doc = "An archive row was malformed."]
    #[error("archive row {line} is malformed")]
    Row {
        #[doc = "One-based line number."]
        line: usize,
        #[doc = "Why the row was rejected."]
        #[source]
        source: RowError,
    },
    #[doc = "A rate fell outside the requested window."]
    #[error("rate is outside the requested window")]
    OutOfWindow,
    #[doc = "A validated value was rejected by the domain model."]
    #[error(transparent)]
    Model(#[from] ModelError),
}

#[doc = "Why one archive row was rejected."]
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum RowError {
    #[doc = "The row did not have exactly the expected comma-separated fields."]
    #[error("row does not have the expected fields")]
    Fields,
    #[doc = "The granularity field was not `hour` or `day`."]
    #[error("unknown granularity")]
    Granularity,
    #[doc = "The source field named no known provenance."]
    #[error("unknown source")]
    Source,
    #[doc = "A field was rejected by the domain model."]
    #[error(transparent)]
    Model(#[from] ModelError),
}
