#![doc = r" Human text of exact amounts, balances and instants shared by reports and listings."]

use crate::args::report::BtcDisplayUnit;
use clams_chart::NormalBalance;
use clams_ledger::{Amount, Decimal, EntrySide, Timestamp, Zone, balances::NetBalance};

#[doc = r" Places at or below which an amount keeps every decimal, as fiat cents do."]
const KEPT_PLACES: u8 = 2;

#[doc = r" Millisatoshis per whole Bitcoin (`100_000_000 * 1_000`)."]
const MSATS_PER_BTC: u128 = 100_000_000_000;

#[doc = r" Millisatoshis per satoshi."]
const MSATS_PER_SAT: u128 = 1_000;

#[doc = r" An exact amount with its whole part grouped by thousands: `1,234.50`."]
#[doc = r""]
#[doc = r" Amounts with two places or fewer keep them all. Finer amounts, such as satoshis carrying"]
#[doc = r" millisatoshis, drop a fraction of only zeros (`100,198`) and keep any other (`99.125`)."]
#[doc = r" `--plain` keeps the exact decimal unchanged for scripts: `100198.000`."]
pub(crate) fn amount(value: Amount) -> String {
    let text = value.to_string();
    if crate::presentation::plain() {
        return text;
    }
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let fraction = if value.precision() > KEPT_PLACES && fraction.bytes().all(|digit| digit == b'0')
    {
        ""
    } else {
        fraction
    };
    grouped(whole, fraction)
}

#[doc = r" An exact decimal, such as a price, with its whole part grouped by thousands: `62,817.96`."]
#[doc = r" `--plain` keeps the exact decimal unchanged."]
pub(crate) fn decimal(value: Decimal) -> String {
    decimal_text(&value.to_string())
}

#[doc = r" Exact decimal text grouped by thousands (`62,817.96`), or unchanged under `--plain`."]
pub(crate) fn decimal_text(text: &str) -> String {
    if crate::presentation::plain() {
        return text.to_owned();
    }
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    grouped(whole, fraction)
}

fn grouped(whole: &str, fraction: &str) -> String {
    let (sign, digits) = whole
        .strip_prefix('-')
        .map_or(("", whole), |digits| ("-", digits));
    let mut grouped = String::from(sign);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && digits.len().saturating_sub(index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    if !fraction.is_empty() {
        grouped.push('.');
        grouped.push_str(fraction);
    }
    grouped
}

#[doc = r" `amount` with a leading minus, except for zero: losses and contrary balances read as negative."]
pub(crate) fn negative(value: Amount) -> String {
    if value.value().is_zero() {
        amount(value)
    } else {
        format!("-{}", amount(value))
    }
}

#[doc = r" Formats a satoshi amount (precision 3) in whole BTC: 8 decimal places, or 11 when millisatoshis are non-zero."]
pub(crate) fn btc_amount(value: Amount) -> String {
    let msats = value.value().mantissa().unsigned_abs();
    let whole = msats.checked_div(MSATS_PER_BTC).unwrap_or(0);
    let sub = msats.checked_rem(MSATS_PER_BTC).unwrap_or(0);
    let whole_text = whole.to_string();
    let fraction = if sub.checked_rem(MSATS_PER_SAT).unwrap_or(0) == 0 {
        let sats = sub.checked_div(MSATS_PER_SAT).unwrap_or(0);
        format!("{sats:08}")
    } else {
        format!("{sub:011}")
    };
    if crate::presentation::plain() {
        format!("{whole_text}.{fraction}")
    } else {
        grouped(&whole_text, &fraction)
    }
}

#[doc = r" Formats a satoshi amount (precision 3) in whole millisatoshis (`1 sat = 1,000 msat`)."]
pub(crate) fn msat_amount(value: Amount) -> String {
    let msats = value.value().mantissa().unsigned_abs().to_string();
    if crate::presentation::plain() {
        msats
    } else {
        grouped(&msats, "")
    }
}

#[doc = r" Whether a precision-3 satoshi amount carries a non-zero millisatoshi fraction."]
pub(crate) fn has_sub_satoshi(value: Amount) -> bool {
    value.precision() == 3
        && value
            .value()
            .mantissa()
            .unsigned_abs()
            .checked_rem(MSATS_PER_SAT)
            .unwrap_or(0)
            != 0
}

#[doc = r" Formats a satoshi-denominated Bitcoin amount in satoshis, whole millisatoshis, or whole BTC (`--plain` retains satoshis)."]
pub(crate) fn sat_amount(value: Amount, unit: BtcDisplayUnit) -> String {
    if crate::presentation::plain() {
        return amount(value);
    }
    match unit {
        BtcDisplayUnit::Sat => amount(value),
        BtcDisplayUnit::Msat => msat_amount(value),
        BtcDisplayUnit::Btc => btc_amount(value),
    }
}

#[doc = r" `sat_amount` with a leading minus except for zero (`--plain` retains satoshis)."]
pub(crate) fn sat_negative(value: Amount, unit: BtcDisplayUnit) -> String {
    if crate::presentation::plain() {
        return negative(value);
    }
    if value.value().is_zero() {
        sat_amount(value, unit)
    } else {
        format!("-{}", sat_amount(value, unit))
    }
}

#[doc = r" Short unit label for satoshi-denominated Bitcoin columns (`sat`, `msat` or `BTC`)."]
pub(crate) const fn btc_unit_label(unit: BtcDisplayUnit) -> &'static str {
    match unit {
        BtcDisplayUnit::Sat => "sat",
        BtcDisplayUnit::Msat => "msat",
        BtcDisplayUnit::Btc => "BTC",
    }
}

#[doc = r" A net balance rendered by `format_amount`, prefixed with `-` when contrary to `normal`."]
pub(crate) fn signed_balance(
    value: NetBalance,
    normal: NormalBalance,
    format_amount: impl FnOnce(Amount) -> String,
) -> String {
    let contrary = match (value.side(), normal) {
        (Some(EntrySide::Debit), NormalBalance::Credit)
        | (Some(EntrySide::Credit), NormalBalance::Debit) => true,
        (Some(EntrySide::Debit), NormalBalance::Debit)
        | (Some(EntrySide::Credit), NormalBalance::Credit)
        | (None, NormalBalance::Debit | NormalBalance::Credit)
        | (_, _) => false,
    };
    let text = format_amount(value.amount());
    if contrary && !value.amount().value().is_zero() {
        format!("-{text}")
    } else {
        text
    }
}

#[doc = r" A net balance in the direction of an account's normal side: positive on that side, negative"]
#[doc = r" on the other, so assets and expenses read positive as debits and liabilities, equity and"]
#[doc = r" income read positive as credits."]
pub(crate) fn balance(value: NetBalance, normal: NormalBalance) -> String {
    signed_balance(value, normal, amount)
}

#[doc = r" An asset's code, followed by its unit when the unit differs: `BTC (sat)`, `USD`."]
pub(crate) fn asset_unit(code: &str, unit: &str) -> String {
    if unit == code {
        code.to_owned()
    } else {
        format!("{code} ({unit})")
    }
}

#[doc = r" A UTC instant to the second, with any nonzero fraction kept so distinct instants read"]
#[doc = r" distinctly: `2026-09-01 10:02:00 UTC`, `2026-09-01 10:02:00.000000001 UTC`."]
pub(crate) fn utc(instant: Timestamp) -> String {
    instant.format_utc("%Y-%m-%d %H:%M:%S%.f UTC")
}

#[doc = r" Formats `instant` in local `zone` without fractional noise when zero, plus the offset."]
pub(crate) fn zoned(instant: Timestamp, zone: Zone) -> String {
    if zone == Zone::utc() {
        return utc(instant);
    }
    let offset_seconds = zone.utc_offset_seconds(instant);
    let Some(shifted) = instant.checked_add_seconds(i64::from(offset_seconds)) else {
        return utc(instant);
    };
    let sign = if offset_seconds < 0 { '-' } else { '+' };
    let abs = offset_seconds.unsigned_abs();
    let hours = abs.checked_div(3_600).unwrap_or(0);
    let minutes = abs
        .checked_rem(3_600)
        .unwrap_or(0)
        .checked_div(60)
        .unwrap_or(0);
    format!(
        "{} {sign}{hours:02}:{minutes:02}",
        shifted.format_utc("%Y-%m-%d %H:%M:%S%.f")
    )
}

#[doc = r" Wall-clock timestamp text in `zone` without offset, used for compact table headers."]
pub(crate) fn zoned_wall(instant: Timestamp, zone: Zone) -> String {
    let offset_seconds = zone.utc_offset_seconds(instant);
    let shifted = instant
        .checked_add_seconds(i64::from(offset_seconds))
        .unwrap_or(instant);
    let date = shifted.date_utc();
    let fraction = shifted.timestamp_subsec_nanos();
    if shifted.hour() == 0 && shifted.minute() == 0 && shifted.second() == 0 && fraction == 0 {
        date.to_string()
    } else {
        shifted.format_utc("%Y-%m-%d %H:%M:%S%.f")
    }
}

#[doc = r" Current UTC timestamp from the system clock."]
pub(crate) fn now_timestamp() -> Timestamp {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(elapsed) => {
            let seconds = i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX);
            Timestamp::from_timestamp(seconds, elapsed.subsec_nanos()).unwrap_or(Timestamp::MAX)
        }
        Err(before_epoch) => {
            let gap = before_epoch.duration();
            let seconds = i64::try_from(gap.as_secs()).map_or(i64::MIN, i64::saturating_neg);
            Timestamp::from_timestamp(seconds, 0).unwrap_or(Timestamp::UNIX_EPOCH)
        }
    }
}

#[doc = r" Formats a source timestamp as RFC 3339, falling back to Unix seconds when out of range."]
pub(crate) fn source_rfc3339(time: clams_source::Timestamp) -> String {
    match Timestamp::from_timestamp(time.seconds(), time.nanoseconds()) {
        Some(timestamp) => timestamp.to_rfc3339(),
        None => format!("Unix {}.{:09}", time.seconds(), time.nanoseconds()),
    }
}

#[doc = r" Formats signed Unix milliseconds as RFC 3339 UTC, falling back to Unix milliseconds when out of range."]
pub(crate) fn millis_rfc3339(millis: i64) -> String {
    let seconds = millis.div_euclid(1_000);
    let subsec_nanos = u32::try_from(millis.rem_euclid(1_000))
        .unwrap_or(0)
        .saturating_mul(1_000_000);
    match Timestamp::from_timestamp(seconds, subsec_nanos) {
        Some(timestamp) => timestamp.to_rfc3339(),
        None => format!("Unix {millis}ms"),
    }
}
