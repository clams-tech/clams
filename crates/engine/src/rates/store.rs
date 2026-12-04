#![doc = "SQLite adapter that gives the rate sync its stored per-pair state."]

use clams_rates::{CurrencyPair, PairState, RateBatch, RateStore, UtcHour};
use clams_storage_sqlite::SqliteStore;

use super::{RatesError, convert::batch_record};

pub(super) fn hour(seconds: Option<i64>) -> Result<Option<UtcHour>, RatesError> {
    seconds
        .map(UtcHour::from_unix_seconds)
        .transpose()
        .map_err(RatesError::from)
}

pub(super) struct SqliteRateStore<'store>(pub(super) &'store mut SqliteStore);

impl RateStore for SqliteRateStore<'_> {
    type Error = RatesError;

    fn state(&self, pair: &CurrencyPair) -> Result<PairState, RatesError> {
        let coverage = self.0.rate_coverage(&pair.to_string())?;
        Ok(PairState::new(
            pair.clone(),
            hour(coverage.archive_through)?,
            hour(coverage.latest)?,
        )
        .with_archive_etag(coverage.archive_etag))
    }

    fn persist(&mut self, batch: &RateBatch) -> Result<(), RatesError> {
        self.0.persist_rate_batch(&batch_record(batch)?)?;
        Ok(())
    }
}
