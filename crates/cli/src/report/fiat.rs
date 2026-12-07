#![doc = "Shared multi-fiat `--fiat USD,EUR` parsing and cached BTC-to-fiat valuation for reports and journals."]

mod recovery;

pub(crate) use recovery::{RateRecovery, latest_rate_info, rate_recovery};

use std::collections::BTreeMap;

use clams_engine::api::event_metadata::EventBtcFiatOverride;
use clams_engine::{EngineRead, rates::RateLookup};
use clams_ledger::{Amount, Decimal, EntrySide, Timestamp, balances::NetBalance};
use clams_rates::{CurrencyPair, FiatCode, UtcHour};
use serde_json::{Map, Value, json};

use crate::storage::CliResult;

#[doc = "Parses optional comma-separated `--fiat` currency codes, deduplicating in order."]
pub(crate) fn parse_optional(raw: &[String]) -> CliResult<Vec<FiatCode>> {
    let mut out = Vec::new();
    for code in raw {
        let parsed = FiatCode::parse(code.trim())?;
        if !out.contains(&parsed) {
            out.push(parsed);
        }
    }
    Ok(out)
}

#[doc = "Parses comma-separated `--fiat` codes, falling back to the book's reporting currency when empty."]
pub(crate) fn parse_or_default(read: &EngineRead<'_>, raw: &[String]) -> CliResult<Vec<FiatCode>> {
    let parsed = parse_optional(raw)?;
    if !parsed.is_empty() {
        return Ok(parsed);
    }
    Ok(vec![crate::setup::reporting_fiat(read, None)?])
}

#[doc = "Parses `--fiat` codes, falling back to the book's reporting currency if configured (or native-only when unset)."]
pub(crate) fn parse_or_configured(
    read: &EngineRead<'_>,
    raw: &[String],
) -> CliResult<Vec<FiatCode>> {
    let parsed = parse_optional(raw)?;
    if !parsed.is_empty() {
        return Ok(parsed);
    }
    let Some(id) = read.root_info()?.reporting_currency else {
        return Ok(Vec::new());
    };
    let Some(record) = read.asset(id)? else {
        return Ok(Vec::new());
    };
    Ok(vec![FiatCode::parse(&record.definition.code)?])
}

#[doc = "Whether an asset code is satoshi-denominated Bitcoin (`BTC` or `L-BTC`)."]
pub(crate) fn is_bitcoin_code(code: &str) -> bool {
    code == "BTC" || code == "L-BTC"
}

#[doc = "Result of valuing an exact quantity into one fiat currency at a specific timestamp."]
#[derive(Clone, Debug)]
pub(crate) struct FiatValuation {
    pub(crate) fiat: FiatCode,
    pub(crate) status: &'static str,
    pub(crate) value: Option<Decimal>,
    pub(crate) rate: Option<Decimal>,
    pub(crate) rate_at: Option<String>,
    pub(crate) latest_rate_at: Option<String>,
    pub(crate) upstream_lag: bool,
    pub(crate) next_command: Option<String>,
}

impl FiatValuation {
    #[doc = "Formats the signed fiat value to exact 2-decimal precision, e.g. `-12.34` or `100.00`."]
    pub(crate) fn formatted_value(&self) -> CliResult<Option<String>> {
        self.value.map(format_signed_fiat).transpose()
    }

    #[doc = "JSON representation of this fiat valuation."]
    pub(crate) fn to_json(&self) -> CliResult<Value> {
        let mut map = Map::from_iter([
            ("fiat".to_owned(), json!(self.fiat.as_str())),
            ("status".to_owned(), json!(self.status)),
            ("value".to_owned(), json!(self.formatted_value()?)),
            ("precision".to_owned(), json!(2)),
            (
                "rate".to_owned(),
                json!(self.rate.map(|rate| rate.to_string())),
            ),
            ("rate_at".to_owned(), json!(self.rate_at)),
            ("next_command".to_owned(), json!(self.next_command)),
        ]);
        if self.latest_rate_at.is_some() || self.upstream_lag {
            map.insert("latest_rate_at".to_owned(), json!(self.latest_rate_at));
            map.insert("upstream_lag".to_owned(), json!(self.upstream_lag));
        }
        Ok(Value::Object(map))
    }
}

#[doc = "Cached offline BTC-to-fiat pricer over one read snapshot."]
#[derive(Default)]
pub(crate) struct FiatPricer {
    cache: BTreeMap<(FiatCode, i64), RateLookup>,
}

impl FiatPricer {
    #[doc = "Looks up the cached BTC-to-`fiat` rate for the UTC hour containing `at`."]
    pub(crate) fn lookup(
        &mut self,
        read: &EngineRead<'_>,
        fiat: &FiatCode,
        at: Timestamp,
    ) -> CliResult<RateLookup> {
        let hour = UtcHour::floor_unix_seconds(at.timestamp())?;
        let key = (fiat.clone(), hour.unix_seconds());
        if let Some(cached) = self.cache.get(&key) {
            return Ok(cached.clone());
        }
        let pair = CurrencyPair::btc_to(fiat.clone());
        let found = read.exchange_rate(&pair, hour)?;
        self.cache.insert(key, found.clone());
        Ok(found)
    }

    #[doc = "Values a signed satoshi quantity into `fiat` at `at`, honoring any matching manual rate override."]
    pub(crate) fn value_sats(
        &mut self,
        read: &EngineRead<'_>,
        fiat: &FiatCode,
        at: Timestamp,
        signed_sats: Decimal,
        manual_override: Option<&EventBtcFiatOverride>,
    ) -> CliResult<FiatValuation> {
        let pair_text = CurrencyPair::btc_to(fiat.clone()).to_string();
        if let Some(override_rate) = manual_override
            && override_rate.pair == pair_text
        {
            let value = sats_to_fiat(signed_sats, override_rate.rate)?;
            return Ok(FiatValuation {
                fiat: fiat.clone(),
                status: "override",
                value: Some(value),
                rate: Some(override_rate.rate),
                rate_at: Some(at.to_rfc3339()),
                latest_rate_at: None,
                upstream_lag: false,
                next_command: None,
            });
        }
        let found = self.lookup(read, fiat, at)?;
        match &found {
            RateLookup::Found(rate) => {
                let price = Decimal::from_str_exact(&rate.price().to_string())?;
                let value = sats_to_fiat(signed_sats, price)?;
                let rate_at = Timestamp::from_timestamp(rate.at().unix_seconds(), 0)
                    .map(Timestamp::to_rfc3339);
                Ok(FiatValuation {
                    fiat: fiat.clone(),
                    status: "found",
                    value: Some(value),
                    rate: Some(price),
                    rate_at,
                    latest_rate_at: None,
                    upstream_lag: false,
                    next_command: None,
                })
            }
            RateLookup::Stale { rate, .. } => {
                let price = Decimal::from_str_exact(&rate.price().to_string())?;
                let rate_at = Timestamp::from_timestamp(rate.at().unix_seconds(), 0)
                    .map(Timestamp::to_rfc3339);
                let recovery = rate_recovery(read, fiat, &found, None)?;
                Ok(FiatValuation {
                    fiat: fiat.clone(),
                    status: "stale",
                    value: None,
                    rate: Some(price),
                    rate_at,
                    latest_rate_at: recovery.latest_rate_at,
                    upstream_lag: recovery.upstream_lag,
                    next_command: recovery.next_command,
                })
            }
            RateLookup::Missing | _ => {
                let recovery = rate_recovery(read, fiat, &found, None)?;
                Ok(FiatValuation {
                    fiat: fiat.clone(),
                    status: "missing",
                    value: None,
                    rate: None,
                    rate_at: None,
                    latest_rate_at: recovery.latest_rate_at,
                    upstream_lag: recovery.upstream_lag,
                    next_command: recovery.next_command,
                })
            }
        }
    }

    #[doc = "Values a signed native asset quantity into `fiat` when it is BTC/L-BTC or already `fiat`."]
    pub(crate) fn value_asset(
        &mut self,
        read: &EngineRead<'_>,
        fiat: &FiatCode,
        at: Timestamp,
        asset_code: Option<&str>,
        signed_amount: Decimal,
        manual_override: Option<&EventBtcFiatOverride>,
    ) -> CliResult<Option<FiatValuation>> {
        let Some(code) = asset_code else {
            return Ok(None);
        };
        if code == fiat.as_str() {
            return Ok(Some(FiatValuation {
                fiat: fiat.clone(),
                status: "native",
                value: Some(signed_amount),
                rate: Some(Decimal::ONE),
                rate_at: None,
                latest_rate_at: None,
                upstream_lag: false,
                next_command: None,
            }));
        }
        if is_bitcoin_code(code) {
            return Ok(Some(self.value_sats(
                read,
                fiat,
                at,
                signed_amount,
                manual_override,
            )?));
        }
        Ok(None)
    }

    #[doc = "Values a collection of `(asset_code, signed_amount)` items into a map keyed by fiat code."]
    pub(crate) fn value_items(
        &mut self,
        read: &EngineRead<'_>,
        fiats: &[FiatCode],
        at: Timestamp,
        items: &[(Option<&str>, Decimal)],
        manual_override: Option<&EventBtcFiatOverride>,
    ) -> CliResult<Map<String, Value>> {
        let mut map = Map::new();
        for fiat in fiats {
            let mut sum = Decimal::ZERO;
            let mut priced_any = false;
            let mut skipped_unpriced = false;
            let mut missing_status: Option<&'static str> = None;
            let mut rate_used: Option<Decimal> = None;
            let mut rate_at: Option<String> = None;
            let mut latest_rate_at: Option<String> = None;
            let mut upstream_lag = false;
            let mut next_command: Option<String> = None;
            for (code, amount) in items {
                if let Some(val) =
                    self.value_asset(read, fiat, at, *code, *amount, manual_override)?
                {
                    if let Some(v) = val.value {
                        sum = sum.checked_add(v).ok_or("fiat valuation sum overflow")?;
                        priced_any = true;
                        if val.status != "native" {
                            rate_used = val.rate;
                            rate_at = val.rate_at;
                        }
                    } else {
                        missing_status = Some(val.status);
                        latest_rate_at = val.latest_rate_at;
                        upstream_lag = val.upstream_lag;
                        next_command = val.next_command;
                    }
                } else if !amount.is_zero() {
                    skipped_unpriced = true;
                }
            }
            let entry = if let Some(status) = missing_status {
                FiatValuation {
                    fiat: fiat.clone(),
                    status,
                    value: None,
                    rate: rate_used,
                    rate_at,
                    latest_rate_at,
                    upstream_lag,
                    next_command,
                }
            } else if priced_any {
                FiatValuation {
                    fiat: fiat.clone(),
                    status: if skipped_unpriced { "partial" } else { "found" },
                    value: Some(sum),
                    rate: rate_used,
                    rate_at,
                    latest_rate_at: None,
                    upstream_lag: false,
                    next_command: None,
                }
            } else {
                FiatValuation {
                    fiat: fiat.clone(),
                    status: "unpriced_asset",
                    value: None,
                    rate: None,
                    rate_at: None,
                    latest_rate_at: None,
                    upstream_lag: false,
                    next_command: None,
                }
            };
            map.insert(fiat.as_str().to_owned(), entry.to_json()?);
        }
        Ok(map)
    }
}

#[doc = "Converts a `NetBalance` with its normal side into a signed decimal."]
pub(crate) fn signed_net(
    net: NetBalance,
    normal: clams_chart::NormalBalance,
) -> CliResult<Decimal> {
    let raw = net.amount().value();
    let Some(side) = net.side() else {
        return Ok(Decimal::ZERO);
    };
    let positive = matches!(
        (normal, side),
        (clams_chart::NormalBalance::Debit, EntrySide::Debit)
            | (clams_chart::NormalBalance::Credit, EntrySide::Credit)
    );
    if positive {
        Ok(raw)
    } else {
        Decimal::ZERO
            .checked_sub(raw)
            .ok_or_else(|| "signed net balance overflow".into())
    }
}

#[doc = "Formats a signed fiat decimal to exact 2-decimal precision."]
pub(crate) fn format_signed_fiat(value: Decimal) -> CliResult<String> {
    let rounded = value.round_dp_midpoint_away(2);
    let abs = Amount::new(rounded.abs(), 2)?;
    if rounded.is_sign_negative() && !rounded.is_zero() {
        Ok(format!("-{abs}"))
    } else {
        Ok(abs.to_string())
    }
}

fn sats_to_fiat(signed_sats: Decimal, price_per_btc: Decimal) -> CliResult<Decimal> {
    let btc = signed_sats
        .checked_div(Decimal::from(100_000_000_u64))
        .ok_or("fiat valuation division overflow")?;
    btc.checked_mul(price_per_btc)
        .ok_or_else(|| "fiat valuation overflow".into())
}
