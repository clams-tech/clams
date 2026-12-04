#![doc = r" Validated batch of rates for one currency pair and kind."]
use crate::{error::ModelError, pair::CurrencyPair, plan::PairState, rate::Rate, time::UtcHour};

#[doc = "Which fetch path produced a batch."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchKind {
    #[doc = "A complete bulk archive for the pair. Never empty."]
    Archive,
    #[doc = "Recent candles beyond local coverage. May be empty when no trades occurred."]
    Recent,
}

#[doc = "Validated rates for one pair, strictly ascending by timestamp, ready to persist."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RateBatch {
    pair: CurrencyPair,
    kind: BatchKind,
    rates: Vec<Rate>,
    etag: Option<String>,
}

impl RateBatch {
    #[doc = "Assemble a batch."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects rates that are not strictly ascending."]
    pub fn new(pair: CurrencyPair, kind: BatchKind, rates: Vec<Rate>) -> Result<Self, ModelError> {
        if !rates.windows(2).all(|window| match window {
            [earlier, later] => earlier.at() < later.at(),
            _ => true,
        }) {
            return Err(ModelError::NotAscending);
        }
        Ok(Self {
            pair,
            kind,
            rates,
            etag: None,
        })
    }

    #[doc = "Attach the server `ETag` returned with this batch."]
    #[must_use]
    pub fn with_etag(mut self, etag: Option<String>) -> Self {
        self.etag = etag;
        self
    }

    #[doc = "The server `ETag` returned with this batch, if any."]
    #[must_use]
    pub fn etag(&self) -> Option<&str> {
        self.etag.as_deref()
    }

    #[doc = "The pair every rate belongs to."]
    #[must_use]
    pub const fn pair(&self) -> &CurrencyPair {
        &self.pair
    }

    #[doc = "The fetch path."]
    #[must_use]
    pub const fn kind(&self) -> BatchKind {
        self.kind
    }

    #[doc = "Rates in ascending timestamp order."]
    #[must_use]
    pub fn rates(&self) -> &[Rate] {
        &self.rates
    }

    #[doc = "Timestamp of the newest rate, if any."]
    #[must_use]
    pub fn last_at(&self) -> Option<UtcHour> {
        self.rates.last().map(Rate::at)
    }
}

#[doc = "The persistence boundary. Implementations live in storage crates."]
#[doc = ""]
#[doc = "`persist` must be atomic per batch and idempotent for repeated timestamps. A persisted"]
#[doc = "`Archive` batch must be reflected by `state` as `archive_through`, and the newest persisted"]
#[doc = "rate of any batch as `latest`. `state` may read only rate coverage, never accounting data."]
pub trait RateStore {
    #[doc = "Storage failure."]
    type Error;

    #[doc = "Coverage currently held locally for `pair`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns the storage failure."]
    fn state(&self, pair: &CurrencyPair) -> Result<PairState, Self::Error>;

    #[doc = "Durably store a batch before returning."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns the storage failure; nothing from the batch may be visible."]
    fn persist(&mut self, batch: &RateBatch) -> Result<(), Self::Error>;
}
