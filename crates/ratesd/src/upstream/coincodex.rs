#![doc = "Bundled `CoinCodex` daily close dataset for early USD history."]
use chrono::DateTime;
use clams_rates::{ModelError, UtcHour, parse_price};

use super::UpstreamError;
use crate::series::Series;

const DATASET: &str = include_str!("../../data/coincodex-btc-usd-daily-close.csv");
const HEADER: &str = "timestamp,close_usd_per_btc";
const SECONDS_PER_HOUR: i64 = 3600;

#[doc = "The embedded `CoinCodex` `BTC-USD` daily closes from 2010-07-17 to 2011-12-20."]
#[doc = ""]
#[doc = "The dataset stamps each daily close at 23:00 UTC of its day. A close is known only when the"]
#[doc = "day ends, so each value is labelled one hour later, at 00:00 UTC of the next day."]
pub(crate) fn load() -> Result<Series, UpstreamError> {
    parse(DATASET)
}

fn parse(text: &str) -> Result<Series, UpstreamError> {
    let mut lines = text.lines();
    if lines.next() != Some(HEADER) {
        return Err(UpstreamError::Dataset(1));
    }
    let rows = (2..)
        .zip(lines)
        .map(|(number, line)| parse_row(line, number))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Series::new(rows)?)
}

fn parse_row(line: &str, number: usize) -> Result<(UtcHour, rust_decimal::Decimal), UpstreamError> {
    let (timestamp, close) = line.split_once(',').ok_or(UpstreamError::Dataset(number))?;
    let stamped = DateTime::parse_from_rfc3339(timestamp).map_err(UpstreamError::Date)?;
    Ok((
        UtcHour::from_unix_seconds(
            stamped
                .timestamp()
                .checked_add(SECONDS_PER_HOUR)
                .ok_or(ModelError::TimestampOutOfRange)?,
        )?,
        parse_price(close)?,
    ))
}
