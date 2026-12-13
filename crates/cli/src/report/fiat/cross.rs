#![doc = "Cross-fiat valuation derived offline from cached BTC-fiat rates (`BTC-<target> / BTC-<source>`)."]

use clams_engine::{EngineRead, rates::RateLookup};
use clams_ledger::{Decimal, Timestamp};
use clams_rates::FiatCode;

use super::{FiatPricer, FiatValuation, rate_recovery};
use crate::storage::CliResult;

#[doc = "Decimal places kept when reporting a derived cross-fiat exchange rate."]
const CROSS_RATE_SCALE: u32 = 6;

#[doc = "Result of inspecting one BTC-fiat leg of a cross-fiat conversion."]
struct LegPrice {
    price: Option<Decimal>,
    status: &'static str,
    rate_at: Option<String>,
    age_hours: Option<i64>,
    latest_rate_at: Option<String>,
    upstream_lag: bool,
    needs_sync: bool,
}

#[doc = "Builds a zero valuation in `fiat` for an empty or all-zero native quantity."]
pub(super) fn zero_valuation(fiat: &FiatCode) -> FiatValuation {
    FiatValuation {
        fiat: fiat.clone(),
        status: "native",
        value: Some(Decimal::ZERO),
        rate: None,
        rate_at: None,
        age_hours: None,
        latest_rate_at: None,
        upstream_lag: false,
        next_command: None,
    }
}

#[doc = "Values `signed_amount` of `source_fiat` into `target_fiat` via `BTC-<target> / BTC-<source>`."]
pub(super) fn value_cross_fiat(
    pricer: &mut FiatPricer,
    read: &EngineRead<'_>,
    target_fiat: &FiatCode,
    source_fiat: &FiatCode,
    at: Timestamp,
    signed_amount: Decimal,
) -> CliResult<FiatValuation> {
    let target_lookup = pricer.lookup(read, target_fiat, at)?;
    let source_lookup = pricer.lookup(read, source_fiat, at)?;
    let target = inspect_leg(read, target_fiat, &target_lookup)?;
    let source = inspect_leg(read, source_fiat, &source_lookup)?;
    let (Some(target_price), Some(source_price)) = (target.price, source.price) else {
        return Ok(unpriced_cross(target_fiat, source_fiat, &target, &source));
    };
    if source_price.is_zero() {
        return Ok(unpriced_cross(target_fiat, source_fiat, &target, &source));
    }
    let value = signed_amount
        .checked_mul(target_price)
        .and_then(|numerator| numerator.checked_div(source_price))
        .ok_or("cross-fiat valuation overflow")?;
    let rate = target_price
        .checked_div(source_price)
        .ok_or("cross-fiat rate overflow")?
        .round_dp_midpoint_away(CROSS_RATE_SCALE);
    let upstream_lag = target.upstream_lag || source.upstream_lag;
    let status = if upstream_lag { "stale" } else { "found" };
    Ok(FiatValuation {
        fiat: target_fiat.clone(),
        status,
        value: Some(value),
        rate: Some(rate),
        rate_at: target.rate_at.or(source.rate_at),
        age_hours: target.age_hours.or(source.age_hours),
        latest_rate_at: target.latest_rate_at.or(source.latest_rate_at),
        upstream_lag,
        next_command: None,
    })
}

fn inspect_leg(read: &EngineRead<'_>, fiat: &FiatCode, lookup: &RateLookup) -> CliResult<LegPrice> {
    match lookup {
        RateLookup::Found(rate) => {
            let price = Decimal::from_str_exact(&rate.price().to_string())?;
            let rate_at =
                Timestamp::from_timestamp(rate.at().unix_seconds(), 0).map(Timestamp::to_rfc3339);
            Ok(LegPrice {
                price: Some(price),
                status: "found",
                rate_at,
                age_hours: None,
                latest_rate_at: None,
                upstream_lag: false,
                needs_sync: false,
            })
        }
        RateLookup::Stale { rate, age_hours } => {
            let price = Decimal::from_str_exact(&rate.price().to_string())?;
            let rate_at =
                Timestamp::from_timestamp(rate.at().unix_seconds(), 0).map(Timestamp::to_rfc3339);
            let recovery = rate_recovery(read, fiat, lookup, None)?;
            Ok(LegPrice {
                price: recovery.upstream_lag.then_some(price),
                status: "stale",
                rate_at,
                age_hours: Some(*age_hours),
                latest_rate_at: recovery.latest_rate_at,
                upstream_lag: recovery.upstream_lag,
                needs_sync: !recovery.upstream_lag,
            })
        }
        RateLookup::Missing | _ => {
            let recovery = rate_recovery(read, fiat, lookup, None)?;
            Ok(LegPrice {
                price: None,
                status: "missing",
                rate_at: None,
                age_hours: None,
                latest_rate_at: recovery.latest_rate_at,
                upstream_lag: false,
                needs_sync: true,
            })
        }
    }
}

fn unpriced_cross(
    target_fiat: &FiatCode,
    source_fiat: &FiatCode,
    target: &LegPrice,
    source: &LegPrice,
) -> FiatValuation {
    let mut sync_codes = Vec::new();
    if target.needs_sync {
        sync_codes.push(target_fiat.as_str());
    }
    if source.needs_sync && source_fiat != target_fiat {
        sync_codes.push(source_fiat.as_str());
    }
    let next_command = (!sync_codes.is_empty())
        .then(|| format!("clams rates sync --fiat {}", sync_codes.join(",")));
    let status = if target.status == "missing" || source.status == "missing" {
        "missing"
    } else {
        "stale"
    };
    FiatValuation {
        fiat: target_fiat.clone(),
        status,
        value: None,
        rate: None,
        rate_at: target.rate_at.clone().or_else(|| source.rate_at.clone()),
        age_hours: target.age_hours.or(source.age_hours),
        latest_rate_at: target
            .latest_rate_at
            .clone()
            .or_else(|| source.latest_rate_at.clone()),
        upstream_lag: false,
        next_command,
    }
}

#[doc = "Accumulates per-item fiat valuations into one strict total without partial sums."]
#[derive(Default)]
pub(super) struct ItemSum {
    sum: Decimal,
    priced_any: bool,
    skipped_unpriced: bool,
    missing_status: Option<&'static str>,
    rate_used: Option<Decimal>,
    rate_at: Option<String>,
    age_hours: Option<i64>,
    latest_rate_at: Option<String>,
    upstream_lag: bool,
    sync_fiats: Vec<String>,
    fallback_command: Option<String>,
}

impl ItemSum {
    pub(super) fn record_unpriced(&mut self) {
        self.skipped_unpriced = true;
    }

    pub(super) fn record(&mut self, val: FiatValuation) -> CliResult<()> {
        if let Some(v) = val.value {
            self.sum = self
                .sum
                .checked_add(v)
                .ok_or("fiat valuation sum overflow")?;
            self.priced_any = true;
            if val.status != "native" {
                self.rate_used = val.rate;
                self.rate_at = val.rate_at;
                if val.upstream_lag {
                    self.upstream_lag = true;
                    self.age_hours = val.age_hours;
                    self.latest_rate_at = val.latest_rate_at;
                }
            }
            return Ok(());
        }
        if self.missing_status != Some("missing") {
            self.missing_status = Some(val.status);
        }
        self.age_hours = self.age_hours.or(val.age_hours);
        if self.latest_rate_at.is_none() {
            self.latest_rate_at = val.latest_rate_at;
        }
        self.upstream_lag = self.upstream_lag || val.upstream_lag;
        collect_sync_fiats(&mut self.sync_fiats, val.next_command.as_deref());
        if self.fallback_command.is_none() {
            self.fallback_command = val.next_command;
        }
        Ok(())
    }

    pub(super) fn finish(self, fiat: &FiatCode) -> FiatValuation {
        let next_command = if self.sync_fiats.is_empty() {
            self.fallback_command
        } else {
            Some(format!(
                "clams rates sync --fiat {}",
                self.sync_fiats.join(",")
            ))
        };
        let (status, value) = if let Some(status) = self.missing_status {
            (status, None)
        } else if self.skipped_unpriced {
            ("unpriced_asset", None)
        } else if !self.priced_any {
            ("native", Some(Decimal::ZERO))
        } else if self.upstream_lag {
            ("stale", Some(self.sum))
        } else {
            ("found", Some(self.sum))
        };
        FiatValuation {
            fiat: fiat.clone(),
            status,
            value,
            rate: self.rate_used,
            rate_at: self.rate_at,
            age_hours: self.age_hours,
            latest_rate_at: self.latest_rate_at,
            upstream_lag: self.upstream_lag,
            next_command,
        }
    }
}

#[doc = "Collects `--fiat` currency codes from a `clams rates sync --fiat ...` recovery command."]
pub(super) fn collect_sync_fiats(sync_fiats: &mut Vec<String>, command: Option<&str>) {
    let Some(command) = command else {
        return;
    };
    let Some(rest) = command.strip_prefix("clams rates sync --fiat ") else {
        return;
    };
    for code in rest
        .split(',')
        .map(str::trim)
        .filter(|code| !code.is_empty())
    {
        if !sync_fiats.iter().any(|existing| existing == code) {
            sync_fiats.push(code.to_owned());
        }
    }
}

#[doc = "Merges `clams rates sync --fiat ...` recovery commands across multiple valuations into one command."]
pub(crate) fn merge_sync_commands(commands: &[Option<&str>]) -> Option<String> {
    let mut sync_fiats = Vec::new();
    let mut fallback: Option<&str> = None;
    for command in commands.iter().copied().flatten() {
        if command.starts_with("clams rates sync --fiat ") {
            collect_sync_fiats(&mut sync_fiats, Some(command));
        } else if fallback.is_none() {
            fallback = Some(command);
        }
    }
    if sync_fiats.is_empty() {
        fallback.map(str::to_owned)
    } else {
        Some(format!("clams rates sync --fiat {}", sync_fiats.join(",")))
    }
}

#[doc = "Formats a `FiatValuation` into a single human table cell, e.g. `8,802.41` or `unpriced (stale)`."]
pub(crate) fn format_cell(valuation: &FiatValuation) -> CliResult<String> {
    match valuation.formatted_value()? {
        Some(text) => Ok(crate::display::decimal_text(&text)),
        None => Ok(format!("unpriced ({})", valuation.status)),
    }
}
