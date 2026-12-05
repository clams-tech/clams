#![doc = r" Exchange-rate commands and shared cached-rate presentation."]

mod browse;
mod get;
mod sync;

use std::time::{SystemTime, UNIX_EPOCH};

use clams_engine::{CancellationToken, rates::RateCoverage};
use clams_ledger::Timestamp;
use clams_rates::{CurrencyPair, FiatCode, Rate, UtcHour};
use serde_json::{Value, json};

use crate::{
    args::rates::{PairListArgs, RatesCommand},
    storage::{CliResult, Output},
};

pub(crate) fn run(command: RatesCommand, cancellation: &CancellationToken) -> CliResult<Output> {
    match command {
        RatesCommand::List(PairListArgs {}) => browse::pairs(),
        RatesCommand::Range(args) => browse::range(&args),
        RatesCommand::Sync(args) => sync::run(&args, cancellation),
        RatesCommand::Get(args) => get::run(&args),
    }
}

#[doc = "The command to fetch available rates in the chosen reporting currency."]
pub(crate) fn sync_command(fiat: &FiatCode) -> String {
    format!("clams rates sync --fiat {}", fiat.as_str())
}

fn pair_for(code: &str) -> CliResult<CurrencyPair> {
    Ok(CurrencyPair::btc_to(FiatCode::parse(code)?))
}

fn now_unix_seconds() -> CliResult<i64> {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH)?;
    Ok(i64::try_from(elapsed.as_secs())?)
}

#[doc = "Formats one UTC hour as RFC 3339, falling back to Unix seconds when out of range."]
pub(crate) fn hour_rfc3339(hour: UtcHour) -> String {
    Timestamp::from_timestamp(hour.unix_seconds(), 0)
        .map_or_else(|| hour.unix_seconds().to_string(), Timestamp::to_rfc3339)
}

pub(crate) fn hour_json(hour: Option<UtcHour>) -> Value {
    hour.map_or(Value::Null, |hour| json!(hour_rfc3339(hour)))
}

pub(crate) fn hour_text(hour: Option<UtcHour>) -> String {
    hour.map_or_else(|| "none".to_owned(), hour_time)
}

#[doc = "An hour as `2026-09-01 10:00 UTC`, or its Unix seconds when it is outside the calendar."]
fn hour_time(hour: UtcHour) -> String {
    Timestamp::from_timestamp(hour.unix_seconds(), 0).map_or_else(
        || format!("Unix {}", hour.unix_seconds()),
        |time| time.format_utc("%Y-%m-%d %H:%M UTC"),
    )
}

#[doc = "A day as `2026-09-01`, or its Unix seconds when it is outside the calendar."]
fn day_text(day: UtcHour) -> String {
    Timestamp::from_timestamp(day.unix_seconds(), 0).map_or_else(
        || format!("Unix {}", day.unix_seconds()),
        |time| time.format_utc("%Y-%m-%d"),
    )
}

fn coverage_json(coverage: &RateCoverage) -> Value {
    json!({
        "pair": coverage.pair.to_string(),
        "archive_through": hour_json(coverage.archive_through),
        "latest": hour_json(coverage.latest),
    })
}

fn coverage_text(coverage: &RateCoverage) -> String {
    format!(
        "Coverage {}: archive through {}; latest {}",
        coverage.pair,
        hour_text(coverage.archive_through),
        hour_text(coverage.latest),
    )
}

#[doc = "Serializes one cached rate with its exact price and provider metadata."]
pub(crate) fn rate_json(rate: &Rate) -> Value {
    json!({
        "hour": hour_rfc3339(rate.at()),
        "price": rate.price().to_string(),
        "source": rate.source().as_str(),
        "granularity": rate.granularity().as_str(),
    })
}
