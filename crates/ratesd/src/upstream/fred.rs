#![doc = r" FRED FX observation fetching."]
use chrono::{DateTime, NaiveDate, NaiveTime};
use clams_rates::{ModelError, UtcHour, parse_price};
use rust_decimal::Decimal;
use serde::Deserialize;

use super::{Fetcher, UpstreamError};
use crate::cross::FxSpec;

#[doc = "The FRED series observations API."]
pub(crate) const OBSERVATIONS_URL: &str = "https://api.stlouisfed.org/fred/series/observations";
const FIRST_OBSERVATION: &str = "2010-01-01";
const OVERLAP_SECONDS: i64 = 2 * 86_400;
const SECONDS_PER_DAY: i64 = 86_400;
const DATE_FORMAT: &str = "%Y-%m-%d";

#[derive(Deserialize)]
struct Response {
    observations: Vec<Observation>,
}

#[derive(Deserialize)]
struct Observation {
    date: String,
    value: String,
}

#[doc = "Parse a FRED observations response."]
#[doc = ""]
#[doc = "An observation dated `D` is the noon New York buying rate of that day, so it is labelled with"]
#[doc = "the end of `D` (00:00 UTC on `D + 1`) and used only from then on. FRED marks days without a"]
#[doc = "rate (holidays) with the value `.`; those observations are skipped and the previous rate"]
#[doc = "stays in force."]
pub(crate) fn parse_observations(body: &[u8]) -> Result<Vec<(UtcHour, Decimal)>, UpstreamError> {
    let response: Response = serde_json::from_slice(body).map_err(UpstreamError::Json)?;
    response
        .observations
        .iter()
        .filter(|observation| observation.value != ".")
        .map(|observation| {
            let date = NaiveDate::parse_from_str(&observation.date, DATE_FORMAT)
                .map_err(UpstreamError::Date)?;
            let end_of_day = date
                .and_time(NaiveTime::MIN)
                .and_utc()
                .timestamp()
                .checked_add(SECONDS_PER_DAY)
                .ok_or(ModelError::TimestampOutOfRange)?;
            Ok((
                UtcHour::from_unix_seconds(end_of_day)?,
                parse_price(&observation.value)?,
            ))
        })
        .collect()
}

#[doc = "Fetch a series from shortly before its newest stored label, or from 2010 when empty."]
#[doc = ""]
#[doc = "The API key travels as a query parameter and appears nowhere else; request errors are"]
#[doc = "stripped of their URL."]
pub(crate) async fn fetch_series(
    fetcher: &Fetcher,
    url: &str,
    api_key: &str,
    spec: &FxSpec,
    since: Option<UtcHour>,
) -> Result<Vec<(UtcHour, Decimal)>, UpstreamError> {
    let start = match since {
        Some(at) => DateTime::from_timestamp(at.unix_seconds().saturating_sub(OVERLAP_SECONDS), 0)
            .ok_or(ModelError::TimestampOutOfRange)?
            .format(DATE_FORMAT)
            .to_string(),
        None => FIRST_OBSERVATION.to_owned(),
    };
    let query = [
        ("series_id", spec.series_id),
        ("api_key", api_key),
        ("file_type", "json"),
        ("sort_order", "asc"),
        ("observation_start", start.as_str()),
    ];
    let body = fetcher.get(url, &query).await?;
    parse_observations(&body)
}
