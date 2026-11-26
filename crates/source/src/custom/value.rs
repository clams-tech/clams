#![doc = "Selected, identified and timestamped values of custom rows."]
use super::{
    CustomAmountMapping, CustomAmountRole, CustomAmountRounding, CustomAmountSelector,
    CustomAmountSign, CustomAmountUnit, CustomAssetAmount, CustomColumnSelector, CustomCsvMapping,
    CustomMoney, CustomQuoteAsset, CustomReviewReason, CustomTextHandling, CustomTimestampEncoding,
    CustomTimestampMapping, MAX_CUSTOM_SOURCE_ID_BYTES,
};
use crate::{Timestamp, native_json, rfc3339};
use clams_ledger::{Amount, AmountError, JournalId};

pub(super) fn selected<'a>(
    raw: Option<&'a str>,
    selector: &CustomColumnSelector,
) -> Option<&'a str> {
    raw.map(|value| match selector.handling {
        CustomTextHandling::Exact => value,
        CustomTextHandling::Trim => value.trim(),
    })
}

pub(super) fn txid(
    raw: Option<&str>,
    selector: &CustomColumnSelector,
) -> Result<Option<String>, CustomReviewReason> {
    let Some(value) = selected(raw, selector).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let parsed = match value.parse::<bitcoin::Txid>() {
        Ok(parsed) => parsed,
        Err(error) => {
            let _: bitcoin::hex::HexToArrayError = error;
            return Err(CustomReviewReason::InvalidTxid);
        }
    };
    Ok(Some(parsed.to_string()))
}

pub(super) fn source_id(
    raw: Option<&str>,
    stream: &str,
    selector: &CustomColumnSelector,
) -> Result<String, CustomReviewReason> {
    let value = selected(raw, selector).ok_or(CustomReviewReason::MissingSourceId)?;
    if value.is_empty() {
        return Err(CustomReviewReason::MissingSourceId);
    }
    if value.len() > MAX_CUSTOM_SOURCE_ID_BYTES
        || value.trim() != value
        || value.chars().any(char::is_control)
        || JournalId::new(value).is_err()
    {
        return Err(CustomReviewReason::InvalidSourceId);
    }
    Ok(format!("custom:{stream}:{value}"))
}

pub(super) fn timestamp(
    raw: Option<&str>,
    mapping: &CustomTimestampMapping,
) -> Result<Timestamp, CustomReviewReason> {
    let value = selected(raw, &mapping.selector).ok_or(CustomReviewReason::MissingTimestamp)?;
    if value.is_empty() {
        return Err(CustomReviewReason::MissingTimestamp);
    }
    match mapping.encoding {
        CustomTimestampEncoding::Rfc3339 => Ok(rfc3339::parse_utc(value)?),
        CustomTimestampEncoding::UtcDateTime => utc_datetime(value),
        CustomTimestampEncoding::UnixSeconds => {
            let seconds =
                native_json::parse_ascii_i64(value).ok_or(CustomReviewReason::InvalidTimestamp)?;
            Ok(Timestamp::new(seconds, 0)?)
        }
        CustomTimestampEncoding::UnixMilliseconds => {
            let milliseconds =
                native_json::parse_ascii_i64(value).ok_or(CustomReviewReason::InvalidTimestamp)?;
            let nanoseconds = u32::try_from(milliseconds.rem_euclid(1000))?
                .checked_mul(1_000_000)
                .ok_or(CustomReviewReason::InvalidTimestamp)?;
            Ok(Timestamp::new(milliseconds.div_euclid(1000), nanoseconds)?)
        }
    }
}

fn utc_datetime(value: &str) -> Result<Timestamp, CustomReviewReason> {
    let parsed = rfc3339::parse_naive(value)?.and_utc();
    Ok(Timestamp::new(
        parsed.timestamp(),
        parsed.timestamp_subsec_nanos(),
    )?)
}

pub(super) fn amount(
    raw: Option<&str>,
    mapping: &CustomAmountMapping,
    role: CustomAmountRole,
    csv_mapping: &CustomCsvMapping,
) -> Result<CustomMoney, CustomReviewReason> {
    let text = match &mapping.selector {
        CustomAmountSelector::LiteralZero => None,
        CustomAmountSelector::ColumnOrZero(selector) => {
            selected(raw, selector).filter(|value| !value.is_empty())
        }
        CustomAmountSelector::Column(selector) => {
            let value = selected(raw, selector).ok_or(CustomReviewReason::MissingAmount(role))?;
            if value.is_empty() {
                return Err(CustomReviewReason::MissingAmount(role));
            }
            Some(value)
        }
    };
    let money = match mapping.unit {
        CustomAmountUnit::Btc
        | CustomAmountUnit::Sat
        | CustomAmountUnit::Msat
        | CustomAmountUnit::Usd
        | CustomAmountUnit::UsdCent => parse_fixed_unit(text, mapping, role)?,
        CustomAmountUnit::Quote | CustomAmountUnit::QuoteMinor => {
            let quote = csv_mapping
                .quote_asset_for(mapping)
                .ok_or(CustomReviewReason::InvalidAmount(role))?;
            let named = !csv_mapping.quote_assets.is_empty() || mapping.asset.is_some();
            parse_quote_unit(text, mapping, quote, named, role)?
        }
    };
    if role != CustomAmountRole::Fee && money.is_zero() {
        return Err(CustomReviewReason::ZeroPrincipal(role));
    }
    Ok(money)
}

fn parse_fixed_unit(
    text: Option<&str>,
    mapping: &CustomAmountMapping,
    role: CustomAmountRole,
) -> Result<CustomMoney, CustomReviewReason> {
    let units = match text {
        None => 0,
        Some(value) => {
            let scale = fixed_precision(mapping.unit);
            parse_u64_units(value, mapping.sign, scale)
                .ok_or(CustomReviewReason::InvalidAmount(role))?
        }
    };
    Ok(match mapping.unit {
        CustomAmountUnit::Btc | CustomAmountUnit::Sat | CustomAmountUnit::Msat => {
            CustomMoney::BtcMsat(units)
        }
        CustomAmountUnit::Usd | CustomAmountUnit::UsdCent => CustomMoney::UsdCents(units),
        CustomAmountUnit::Quote | CustomAmountUnit::QuoteMinor => {
            return Err(CustomReviewReason::InvalidAmount(role));
        }
    })
}

fn parse_quote_unit(
    text: Option<&str>,
    mapping: &CustomAmountMapping,
    quote: &CustomQuoteAsset,
    named: bool,
    role: CustomAmountRole,
) -> Result<CustomMoney, CustomReviewReason> {
    let parsed = match text {
        None => match Amount::zero(quote.precision) {
            Ok(zero) => zero,
            Err(error) => {
                let _: AmountError = error;
                return Err(CustomReviewReason::InvalidAmount(role));
            }
        },
        Some(value) => parse_quote_amount(value, mapping, quote.precision)
            .ok_or(CustomReviewReason::InvalidAmount(role))?,
    };
    if !named && let Ok(minor) = u64::try_from(parsed.value().mantissa()) {
        return Ok(CustomMoney::QuoteMinor(minor));
    }
    Ok(CustomMoney::Asset(CustomAssetAmount {
        code: quote.code.clone(),
        amount: parsed.to_string(),
        precision: quote.precision,
    }))
}

fn parse_quote_amount(value: &str, mapping: &CustomAmountMapping, precision: u8) -> Option<Amount> {
    let magnitude = strip_sign(value, mapping.sign)?;
    if !magnitude.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let parsed = match mapping.unit {
        CustomAmountUnit::Quote => parse_decimal_amount(magnitude, precision, mapping.rounding)?,
        CustomAmountUnit::QuoteMinor => parse_minor_amount(magnitude, precision)?,
        CustomAmountUnit::Btc
        | CustomAmountUnit::Sat
        | CustomAmountUnit::Msat
        | CustomAmountUnit::Usd
        | CustomAmountUnit::UsdCent => return None,
    };
    if mapping.sign == CustomAmountSign::Negative && parsed.value().is_zero() {
        return None;
    }
    Some(parsed)
}

fn parse_decimal_amount(
    text: &str,
    precision: u8,
    rounding: Option<CustomAmountRounding>,
) -> Option<Amount> {
    let parsed = match rounding {
        None => Amount::parse(text, precision),
        Some(CustomAmountRounding::HalfAwayFromZero) => Amount::parse_rounded(text, precision),
    };
    match parsed {
        Ok(amount) => Some(amount),
        Err(error) => {
            let _: AmountError = error;
            None
        }
    }
}

fn parse_minor_amount(digits: &str, precision: u8) -> Option<Amount> {
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if precision == 0 {
        return parse_decimal_amount(digits, 0, None);
    }
    let scale = usize::from(precision);
    let formatted = if digits.len() <= scale {
        let padding = "0".repeat(scale.saturating_sub(digits.len()));
        format!("0.{padding}{digits}")
    } else {
        let (whole, fraction) = digits.split_at_checked(digits.len().saturating_sub(scale))?;
        format!("{whole}.{fraction}")
    };
    parse_decimal_amount(&formatted, precision, None)
}

fn parse_u64_units(value: &str, sign: CustomAmountSign, precision: u8) -> Option<u64> {
    let magnitude = strip_sign(value, sign)?;
    let units = native_json::parse_ascii_decimal(magnitude, u32::from(precision))?;
    if sign == CustomAmountSign::Negative && units == 0 {
        return None;
    }
    Some(units)
}

fn strip_sign(value: &str, sign: CustomAmountSign) -> Option<&str> {
    match sign {
        CustomAmountSign::Unsigned if !matches!(value.as_bytes().first(), Some(b'+' | b'-')) => {
            Some(value)
        }
        CustomAmountSign::Signed => Some(value.strip_prefix(['-', '+']).unwrap_or(value)),
        CustomAmountSign::Negative => value.strip_prefix('-'),
        CustomAmountSign::Unsigned => None,
    }
}

const fn fixed_precision(unit: CustomAmountUnit) -> u8 {
    match unit {
        CustomAmountUnit::Btc => 11,
        CustomAmountUnit::Sat => 3,
        CustomAmountUnit::Msat
        | CustomAmountUnit::UsdCent
        | CustomAmountUnit::Quote
        | CustomAmountUnit::QuoteMinor => 0,
        CustomAmountUnit::Usd => 2,
    }
}
