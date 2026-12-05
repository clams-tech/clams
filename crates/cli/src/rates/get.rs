#![doc = r" Reads cached exchange rates and coverage without initializing the book."]

use clams_engine::rates::RateLookup;
use clams_rates::{Rate, UtcHour};
use serde_json::{Value, json};

use super::{coverage_json, coverage_text, now_unix_seconds, rate_json};
use crate::{
    args::rates::GetRatesArgs,
    storage::{CliResult, Output, record_output},
};

pub(super) fn run(args: &GetRatesArgs) -> CliResult<Output> {
    let fiat = args
        .fiat
        .as_deref()
        .map(clams_rates::FiatCode::parse)
        .transpose()?;
    let at = match args.at.as_deref() {
        Some(raw) => crate::time_input::parse_utc_hour("--at", raw)?,
        None => UtcHour::floor_unix_seconds(now_unix_seconds()?)?,
    };
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let fiat = match fiat {
        Some(fiat) => fiat,
        None => crate::setup::reporting_fiat(&read, None)?,
    };
    let pair = clams_rates::CurrencyPair::btc_to(fiat);
    let coverage = read.rate_coverage(&pair)?;
    let lookup = read.exchange_rate(&pair, at)?;
    let (status, rate, age_hours) = match &lookup {
        RateLookup::Found(rate) => ("found", Some(rate), None),
        RateLookup::Stale { rate, age_hours } => ("stale", Some(rate), Some(*age_hours)),
        RateLookup::Missing => ("missing", None, None),
        _ => ("unknown", None, None),
    };
    let summary = match (&lookup, rate) {
        (RateLookup::Found(_), Some(rate)) => format!("Found {}", rate_text(rate)),
        (RateLookup::Stale { age_hours, .. }, Some(rate)) => format!(
            "Stale {} ({age_hours} hours older than the requested hour; reports treat it as missing)",
            rate_text(rate)
        ),
        _ => "Missing: no rate is stored at or before the requested hour".to_owned(),
    };
    let next = (!matches!(lookup, RateLookup::Found(_))).then(|| super::sync_command(pair.quote()));
    let action = next
        .as_ref()
        .map_or_else(String::new, |command| format!("\nNext: {command}"));
    record_output(
        format!(
            "{} at {}\n{summary}\n{}{action}",
            pair,
            super::hour_time(at),
            coverage_text(&coverage)
        ),
        json!({
            "schema": "clams.rates-get.v1",
            "pair": pair.to_string(),
            "at": super::hour_rfc3339(at),
            "status": status,
            "next_command": next,
            "rate": rate.map_or(Value::Null, rate_json),
            "age_hours": age_hours,
            "coverage": coverage_json(&coverage),
        }),
    )
}

fn rate_text(rate: &Rate) -> String {
    format!(
        "price {} at {} (source {}, granularity {})",
        crate::display::decimal_text(&rate.price().to_string()),
        super::hour_time(rate.at()),
        rate.source().as_str(),
        rate.granularity().as_str(),
    )
}
