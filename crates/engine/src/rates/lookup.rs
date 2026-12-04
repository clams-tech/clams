#![doc = "Local rate coverage lookup for one currency pair."]

use clams_rates::{CurrencyPair, Lookup, Rate, UtcHour, lookup};
use clams_storage_sqlite::api::rates::RateCoverageRecord;

use super::{RatesError, convert::rate_from_record, store::hour};
use crate::EngineRead;

#[doc = r" Rate coverage held locally for one pair."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RateCoverage {
    #[doc = r" The pair."]
    pub pair: CurrencyPair,
    #[doc = r" Hour of the last rate of the newest stored bulk archive, if any."]
    pub archive_through: Option<UtcHour>,
    #[doc = r" Hour of the newest stored rate, if any."]
    pub latest: Option<UtcHour>,
}

impl RateCoverage {
    #[doc = r" Constructs a rate coverage summary for `pair`."]
    #[must_use]
    pub const fn new(
        pair: CurrencyPair,
        archive_through: Option<UtcHour>,
        latest: Option<UtcHour>,
    ) -> Self {
        Self {
            pair,
            archive_through,
            latest,
        }
    }
}

#[doc = r" The stored rate for an hour, classified. There is never a silent default."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RateLookup {
    #[doc = r" A rate whose granularity window covers the requested hour."]
    Found(Rate),
    #[doc = r" The newest earlier rate is older than its window. It is returned for display only;"]
    #[doc = r" reports treat it as missing."]
    Stale {
        #[doc = r" The nearest stored rate at or before the requested hour."]
        rate: Rate,
        #[doc = r" Whole hours between that rate and the requested hour."]
        age_hours: i64,
    },
    #[doc = r" No rate is stored at or before the requested hour."]
    Missing,
}

pub(super) fn coverage_of(
    stored: &RateCoverageRecord,
    pair: &CurrencyPair,
) -> Result<RateCoverage, RatesError> {
    Ok(RateCoverage {
        pair: pair.clone(),
        archive_through: hour(stored.archive_through)?,
        latest: hour(stored.latest)?,
    })
}

impl EngineRead<'_> {
    #[doc = r" Coverage held locally for `pair`, as seen by this committed view."]
    #[doc = r""]
    #[doc = r"# Errors"]
    #[doc = r" Returns storage failures and stored timestamps outside the supported range."]
    pub fn rate_coverage(&self, pair: &CurrencyPair) -> Result<RateCoverage, RatesError> {
        coverage_of(&self.view().rate_coverage(&pair.to_string())?, pair)
    }

    #[doc = r" The stored exchange rate for `at`: the newest rate at or before that hour, classified"]
    #[doc = r" by its granularity window. A later rate is never used. Works offline."]
    #[doc = r""]
    #[doc = r"# Errors"]
    #[doc = r" Returns storage failures and stored rows that violate the rate model."]
    pub fn exchange_rate(
        &self,
        pair: &CurrencyPair,
        at: UtcHour,
    ) -> Result<RateLookup, RatesError> {
        let stored = self
            .view()
            .rate_at_or_before(&pair.to_string(), at.unix_seconds())?
            .as_ref()
            .map(rate_from_record)
            .transpose()?;
        Ok(match lookup(at, stored.as_ref()) {
            Lookup::Found(rate) => RateLookup::Found(rate.clone()),
            Lookup::Stale { rate, age_hours } => RateLookup::Stale {
                rate: rate.clone(),
                age_hours,
            },
            Lookup::Missing | _ => RateLookup::Missing,
        })
    }
}
