#![doc = "Parses CLI timestamps uniformly: RFC 3339 instants, YYYY-MM-DD calendar dates, and UTC hours."]

use chrono::NaiveDate;
use clams_ledger::{DateTime, Utc, Zone};
use clams_rates::UtcHour;

use crate::storage::CliResult;

#[doc = "Parses an RFC 3339 timestamp or `YYYY-MM-DD` date (00:00:00 in `zone`, or UTC when omitted)."]
pub(crate) fn parse_instant(
    flag: &str,
    value: &str,
    zone: Option<Zone>,
) -> CliResult<DateTime<Utc>> {
    if let Ok(timestamp) = DateTime::parse_from_rfc3339(value) {
        return Ok(timestamp.with_timezone(&Utc));
    }
    if value.len() == 10
        && let Ok(date) = NaiveDate::parse_from_str(value, "%Y-%m-%d")
    {
        return zone
            .unwrap_or_else(Zone::utc)
            .day_start(date)
            .ok_or_else(|| {
                format!("{flag} date {value} cannot be represented in the selected time zone")
                    .into()
            });
    }
    Err(format!("{flag} must be an RFC 3339 timestamp or YYYY-MM-DD date").into())
}

#[doc = "Parses an optional RFC 3339 timestamp or `YYYY-MM-DD` date."]
pub(crate) fn parse_optional(
    flag: &str,
    value: Option<&str>,
    zone: Option<Zone>,
) -> CliResult<Option<DateTime<Utc>>> {
    value
        .map(|text| parse_instant(flag, text, zone))
        .transpose()
}

#[doc = "Parses a UTC-hour instant from RFC 3339, `YYYY-MM-DD`, or plain Unix seconds."]
pub(crate) fn parse_utc_hour(flag: &str, value: &str) -> CliResult<UtcHour> {
    if value.len() == 10
        && let Ok(date) = NaiveDate::parse_from_str(value, "%Y-%m-%d")
    {
        let start = Zone::utc()
            .day_start(date)
            .ok_or_else(|| format!("{flag} date {value} is outside the supported range"))?;
        return Ok(UtcHour::from_unix_seconds(start.timestamp())?);
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(value) {
        let utc = parsed.with_timezone(&Utc);
        if utc.timestamp_subsec_nanos() != 0 {
            return Err(format!("{flag} timestamp is not aligned to a UTC hour").into());
        }
        return Ok(UtcHour::from_unix_seconds(utc.timestamp())?);
    }
    UtcHour::parse_unix_seconds(value).map_err(|error| {
        format!(
            "{flag}: {error}; pass an RFC 3339 UTC-hour timestamp, YYYY-MM-DD date, or Unix seconds"
        )
        .into()
    })
}
