#![doc = r" Lookup of the stored rate that covers a given UTC hour."]
use crate::{rate::Rate, time::UtcHour};

#[doc = "The outcome of asking for the rate at an instant. There is no silent default."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup<'a> {
    #[doc = "A rate whose granularity window covers the requested hour."]
    Found(&'a Rate),
    #[doc = "The nearest earlier rate is older than its window. The caller decides whether to use it."]
    Stale {
        #[doc = "The nearest rate at or before the requested hour."]
        rate: &'a Rate,
        #[doc = "Whole hours between the rate and the requested hour."]
        age_hours: i64,
    },
    #[doc = "No rate exists at or before the requested hour. Later rates are never substituted."]
    Missing,
}

#[doc = "Classify the nearest stored rate at or before `at`."]
#[doc = ""]
#[doc = "`prior` is the latest stored rate whose timestamp is not after `at`, or `None`. A rate"]
#[doc = "after `at` is treated as missing: future prices are never substituted."]
#[doc = ""]
#[doc = "```"]
#[doc = "use clams_rates::{Granularity, Lookup, Rate, Source, UtcHour, lookup};"]
#[doc = "use rust_decimal::Decimal;"]
#[doc = ""]
#[doc = "let hour = UtcHour::from_unix_seconds(1_704_067_200)?;"]
#[doc = "let rate = Rate::new(hour, Decimal::new(4_200_000, 2), Granularity::Hour, Source::BITSTAMP)?;"]
#[doc = "assert_eq!(lookup(hour, Some(&rate)), Lookup::Found(&rate));"]
#[doc = "assert_eq!(lookup(hour, None), Lookup::Missing);"]
#[doc = "# Ok::<(), clams_rates::ModelError>(())"]
#[doc = "```"]
#[must_use]
pub fn lookup(at: UtcHour, prior: Option<&Rate>) -> Lookup<'_> {
    let Some(rate) = prior.filter(|rate| rate.at() <= at) else {
        return Lookup::Missing;
    };
    let age_hours = at.hours_since(rate.at());
    if age_hours < rate.granularity().span_hours() {
        Lookup::Found(rate)
    } else {
        Lookup::Stale { rate, age_hours }
    }
}
