#![doc = r" Exchange-rate commands and shared cached-rate presentation."]

mod browse;
mod get;
mod sync;

use std::time::{SystemTime, UNIX_EPOCH};

use clams_engine::rates::RateCoverage;
use clams_rates::{CurrencyPair, FiatCode, Rate, UtcHour};
use serde_json::{Value, json};

use crate::{
    args::rates::{PairListArgs, RatesCommand},
    storage::{CliResult, Output},
};

pub(crate) fn run(command: RatesCommand) -> CliResult<Output> {
    match command {
        RatesCommand::Pairs(PairListArgs {}) => browse::pairs(),
        RatesCommand::Range(args) => browse::range(&args),
        RatesCommand::Sync(args) => sync::run(&args),
        RatesCommand::Get(args) => get::run(&args),
    }
}

#[doc = "The command to fetch available rates in the chosen reporting currency."]
pub(crate) fn sync_command(fiat: &FiatCode) -> String {
    format!("clams-cli rates sync --fiat {}", fiat.as_str())
}

fn pair_for(code: &str) -> CliResult<CurrencyPair> {
    Ok(CurrencyPair::btc_to(FiatCode::parse(code)?))
}

fn now_unix_seconds() -> CliResult<i64> {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH)?;
    Ok(i64::try_from(elapsed.as_secs())?)
}

fn hour_json(hour: Option<UtcHour>) -> Value {
    hour.map_or(Value::Null, |hour| json!(hour.unix_seconds()))
}

fn hour_text(hour: Option<UtcHour>) -> String {
    hour.map_or_else(|| "none".to_owned(), |hour| hour.unix_seconds().to_string())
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
        "hour": rate.at().unix_seconds(),
        "price": rate.price().to_string(),
        "source": rate.source().as_str(),
        "granularity": rate.granularity().as_str(),
    })
}
