#![doc = r" Exchange rate records, batches and their bounds."]

use rust_decimal::Decimal;

use crate::api::StorageError;

#[doc = r" Most rows one batch may carry, matching the largest accepted bulk archive."]
pub const MAX_RATE_BATCH_ROWS: usize = 1_000_000;
#[doc = r" Most fractional digits of a stored price."]
pub const MAX_RATE_PRICE_SCALE: u32 = 12;
#[doc = r" Maximum UTF-8 bytes in a stored rate provenance identifier."]
pub const MAX_RATE_SOURCE_BYTES: usize = clams_ledger::MAX_RATE_SOURCE_BYTES;
#[doc = r" Maximum UTF-8 bytes in a stored exchange-rate archive `ETag`."]
pub const MAX_RATE_ETAG_BYTES: usize = 512;
const SECONDS_PER_HOUR: i64 = 3600;

#[doc = r" Window over which a stored rate is representative."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RateGranularityRecord {
    #[doc = r" Representative for one hour."]
    Hour,
    #[doc = r" Representative for 24 hours."]
    Day,
}

#[doc = r" Validated provenance of a stored rate, as stated by the rate server."]
pub type RateSourceRecord = clams_ledger::RateSource;

#[doc = r" Which fetch path produced a batch."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RateBatchKindRecord {
    #[doc = r" A complete bulk archive. Never empty; it advances the archive end."]
    Archive,
    #[doc = r" Recent rates beyond local coverage. May be empty."]
    Recent,
}

#[doc = r" One exact fiat price of one BTC at a whole UTC hour."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExchangeRateRecord {
    #[doc = r" Unix seconds, a whole hour. The hour at whose end the price was observed."]
    pub at_unix_seconds: i64,
    #[doc = r" Positive exact price with at most [`MAX_RATE_PRICE_SCALE`] fractional digits."]
    pub price: Decimal,
    #[doc = r" Window over which the rate is representative."]
    pub granularity: RateGranularityRecord,
    #[doc = r" Provenance stated by the server."]
    pub source: RateSourceRecord,
}

impl ExchangeRateRecord {
    #[doc = r" Checks the hour alignment and price bounds."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects negative or unaligned timestamps and zero, negative or over-precise prices."]
    pub fn validate(&self) -> Result<(), StorageError> {
        if self.at_unix_seconds < 0 || self.at_unix_seconds % SECONDS_PER_HOUR != 0 {
            return Err(invalid("exchange rate timestamp must be a whole UTC hour"));
        }
        if self.price <= Decimal::ZERO || self.price.scale() > MAX_RATE_PRICE_SCALE {
            return Err(invalid("exchange rate price is out of bounds"));
        }
        Ok(())
    }
}

#[doc = r" Validated rates for one pair, strictly ascending by timestamp."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RateBatchRecord {
    #[doc = r" Pair such as `BTC-USD`."]
    pub pair: String,
    #[doc = r" Fetch path."]
    pub kind: RateBatchKindRecord,
    #[doc = r" Rates in strictly ascending timestamp order."]
    pub rates: Vec<ExchangeRateRecord>,
    #[doc = r" Optional HTTP entity tag reported for a bulk archive."]
    pub etag: Option<String>,
}

impl RateBatchRecord {
    #[doc = r" Checks the pair, row bound, ordering, archive nonemptiness, `ETag` and every rate."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects the first violated bound."]
    pub fn validate(&self) -> Result<(), StorageError> {
        validate_rate_pair(&self.pair)?;
        if let Some(etag) = &self.etag {
            validate_rate_etag(etag)?;
        }
        if self.rates.len() > MAX_RATE_BATCH_ROWS {
            return Err(invalid("exchange rate batch exceeds its row bound"));
        }
        if self.kind == RateBatchKindRecord::Archive && self.rates.is_empty() {
            return Err(invalid("exchange rate archive batch is empty"));
        }
        let ascending = self
            .rates
            .windows(2)
            .all(|window| matches!(window, [a, b] if a.at_unix_seconds < b.at_unix_seconds));
        if !ascending {
            return Err(invalid("exchange rate batch is not strictly ascending"));
        }
        self.rates.iter().try_for_each(ExchangeRateRecord::validate)
    }
}

#[doc = r" Coverage held locally for one pair."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RateCoverageRecord {
    #[doc = r" The pair."]
    pub pair: String,
    #[doc = r" Unix seconds of the last rate of the newest stored archive, if any."]
    pub archive_through: Option<i64>,
    #[doc = r" HTTP entity tag recorded for the latest stored archive, if any."]
    pub archive_etag: Option<String>,
    #[doc = r" Unix seconds of the newest stored rate, if any."]
    pub latest: Option<i64>,
}

#[doc = r" Per-batch outcome counts. `inserted + unchanged + replaced` equals the batch length."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RatePersistReceipt {
    #[doc = r" Rates stored at a new timestamp."]
    pub inserted: u64,
    #[doc = r" Rates identical to the stored rate at their timestamp."]
    pub unchanged: u64,
    #[doc = r" Rates that replaced a different stored value or provenance."]
    pub replaced: u64,
}

impl RatePersistReceipt {
    #[doc = r" Creates a receipt from exact per-batch outcome counts."]
    #[must_use]
    pub const fn new(inserted: u64, unchanged: u64, replaced: u64) -> Self {
        Self {
            inserted,
            unchanged,
            replaced,
        }
    }
}

#[doc = r" Checks an exchange-rate archive `ETag` is non-empty, trimmed, control-free, and within limits."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects empty, oversized, untrimmed, or control-bearing values."]
pub fn validate_rate_etag(etag: &str) -> Result<(), StorageError> {
    if etag.is_empty()
        || etag.len() > MAX_RATE_ETAG_BYTES
        || etag.trim() != etag
        || etag.chars().any(char::is_control)
    {
        return Err(invalid("exchange rate archive ETag is malformed"));
    }
    Ok(())
}

#[doc = r" Checks a pair is `BTC-` followed by three uppercase ASCII letters other than `BTC`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects any other text."]
pub fn validate_rate_pair(pair: &str) -> Result<(), StorageError> {
    let valid = pair.strip_prefix("BTC-").is_some_and(|quote| {
        quote.len() == 3 && quote != "BTC" && quote.bytes().all(|byte| byte.is_ascii_uppercase())
    });
    if valid {
        Ok(())
    } else {
        Err(invalid("exchange rate pair must be BTC- and a fiat code"))
    }
}

fn invalid(message: &str) -> StorageError {
    StorageError::InvalidInput(message.to_owned())
}
