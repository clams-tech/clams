#![doc = "Distinguishes upstream exchange-rate publication lag from an unsynced local rate cache."]

use clams_engine::{EngineRead, rates::RateLookup};
use clams_ledger::Timestamp;
use clams_rates::{CurrencyPair, FiatCode};

use crate::storage::CliResult;

#[doc = "Maximum hour lag at the tip of the local rate cache treated as an upstream publication delay."]
pub(crate) const UPSTREAM_LAG_HOURS: i64 = 2;

#[doc = "Classification and recovery guidance for a missing or stale exchange-rate lookup."]
#[derive(Clone, Debug)]
pub(crate) struct RateRecovery {
    pub(crate) latest_rate_at: Option<String>,
    pub(crate) upstream_lag: bool,
    pub(crate) next_command: Option<String>,
    pub(crate) guidance: String,
}

#[doc = "Distinguishes a recent upstream publication delay from a stale/unsynced local rate cache."]
pub(crate) fn rate_recovery(
    read: &EngineRead<'_>,
    fiat: &FiatCode,
    lookup: &RateLookup,
    as_of_command: Option<&str>,
) -> CliResult<RateRecovery> {
    let pair = CurrencyPair::btc_to(fiat.clone());
    let latest_hour = read.rate_coverage(&pair)?.latest;
    let latest_rate_at = latest_hour
        .and_then(|hour| Timestamp::from_timestamp(hour.unix_seconds(), 0))
        .map(Timestamp::to_rfc3339);
    let sync_cmd = crate::rates::sync_command(fiat);
    Ok(match lookup {
        RateLookup::Found(_) => RateRecovery {
            latest_rate_at,
            upstream_lag: false,
            next_command: None,
            guidance: String::new(),
        },
        RateLookup::Stale { rate, age_hours }
            if latest_hour == Some(rate.at()) && *age_hours <= UPSTREAM_LAG_HOURS =>
        {
            let next_command = match (as_of_command, latest_rate_at.as_deref()) {
                (Some(cmd), Some(ts)) => Some(format!("{cmd} --as-of {ts}")),
                _ => None,
            };
            let guidance = match (as_of_command, latest_rate_at.as_deref()) {
                (Some(cmd), Some(ts)) => format!(
                    "unpriced: upstream rate for this hour is not published yet (latest rate is from {ts}, {age_hours} h earlier); run {cmd} --as-of {ts} for a valued report"
                ),
                (None, Some(ts)) => format!(
                    "unpriced: upstream rate for this hour is not published yet (latest rate is from {ts}, {age_hours} h earlier)"
                ),
                _ => format!("unpriced: upstream rate is {age_hours} h behind cutoff"),
            };
            RateRecovery {
                latest_rate_at,
                upstream_lag: true,
                next_command,
                guidance,
            }
        }
        RateLookup::Stale { age_hours, .. } => RateRecovery {
            latest_rate_at,
            upstream_lag: false,
            next_command: Some(sync_cmd.clone()),
            guidance: format!("unpriced: the cached rate is {age_hours} h old; run {sync_cmd}"),
        },
        RateLookup::Missing => RateRecovery {
            latest_rate_at,
            upstream_lag: false,
            next_command: Some(sync_cmd.clone()),
            guidance: format!("unpriced: no cached rate; run {sync_cmd}"),
        },
        _ => RateRecovery {
            latest_rate_at,
            upstream_lag: false,
            next_command: Some(sync_cmd.clone()),
            guidance: format!("unpriced: unknown cached rate; run {sync_cmd}"),
        },
    })
}

#[doc = "Returns the newest stored rate timestamp for `fiat` and whether it is within the recent upstream lag window."]
pub(crate) fn latest_rate_info(
    read: &EngineRead<'_>,
    fiat: &FiatCode,
) -> CliResult<(Option<String>, bool)> {
    let pair = CurrencyPair::btc_to(fiat.clone());
    let latest_hour = read.rate_coverage(&pair)?.latest;
    let latest_rate_at = latest_hour
        .and_then(|hour| Timestamp::from_timestamp(hour.unix_seconds(), 0))
        .map(Timestamp::to_rfc3339);
    let now_hour =
        clams_rates::UtcHour::floor_unix_seconds(crate::display::now_timestamp().timestamp())?;
    let recent = latest_hour.is_some_and(|hour| now_hour.hours_since(hour) <= UPSTREAM_LAG_HOURS);
    Ok((latest_rate_at, recent))
}
