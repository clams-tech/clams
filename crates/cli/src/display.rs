#![doc = r" Human text of exact amounts, balances and instants shared by reports and listings."]

use clams_chart::NormalBalance;
use clams_ledger::{Amount, DateTime, Decimal, EntrySide, Utc, Zone, balances::NetBalance};

#[doc = r" Places at or below which an amount keeps every decimal, as fiat cents do."]
const KEPT_PLACES: u8 = 2;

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
    let text = value.to_string();
    if crate::presentation::plain() {
        return text;
    }
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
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

#[doc = r" A net balance in the direction of an account's normal side: positive on that side, negative"]
#[doc = r" on the other, so assets and expenses read positive as debits and liabilities, equity and"]
#[doc = r" income read positive as credits."]
pub(crate) fn balance(value: NetBalance, normal: NormalBalance) -> String {
    let contrary = match (value.side(), normal) {
        (Some(EntrySide::Debit), NormalBalance::Credit)
        | (Some(EntrySide::Credit), NormalBalance::Debit) => true,
        (Some(EntrySide::Debit), NormalBalance::Debit)
        | (Some(EntrySide::Credit), NormalBalance::Credit)
        | (None, NormalBalance::Debit | NormalBalance::Credit) => false,
    };
    if contrary {
        negative(value.amount())
    } else {
        amount(value.amount())
    }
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
pub(crate) fn utc(instant: DateTime<Utc>) -> String {
    instant.format("%Y-%m-%d %H:%M:%S%.f UTC").to_string()
}

#[doc = r" An instant in `zone` with its offset, a nonzero fraction kept as in [`utc`]:"]
#[doc = r" `2026-09-01 20:02:00 +10:00`, or as [`utc`] in UTC."]
pub(crate) fn zoned(instant: DateTime<Utc>, zone: Zone) -> String {
    if zone == Zone::utc() {
        return utc(instant);
    }
    instant
        .with_timezone(&zone)
        .format("%Y-%m-%d %H:%M:%S%.f %:z")
        .to_string()
}
