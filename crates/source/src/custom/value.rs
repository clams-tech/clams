#![doc = "Selected, identified and timestamped values of custom rows."]
use super::{
    CustomAmountMapping, CustomAmountRole, CustomAmountSelector, CustomAmountSign,
    CustomAmountUnit, CustomColumnSelector, CustomMoney, CustomReviewReason, CustomTextHandling,
    CustomTimestampEncoding, CustomTimestampMapping, MAX_CUSTOM_SOURCE_ID_BYTES,
};
use crate::{Timestamp, native_json, rfc3339};
use clams_ledger::JournalId;

pub(super) fn selected<'a>(
    raw: Option<&'a str>,
    selector: &CustomColumnSelector,
) -> Option<&'a str> {
    raw.map(|value| match selector.handling {
        CustomTextHandling::Exact => value,
        CustomTextHandling::Trim => value.trim(),
    })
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
    quote_precision: Option<u8>,
) -> Result<CustomMoney, CustomReviewReason> {
    let units = match &mapping.selector {
        CustomAmountSelector::LiteralZero => 0,
        CustomAmountSelector::Column(selector) => {
            let value = selected(raw, selector).ok_or(CustomReviewReason::MissingAmount(role))?;
            if value.is_empty() {
                return Err(CustomReviewReason::MissingAmount(role));
            }
            precision(mapping.unit, quote_precision)
                .and_then(|scale| parse_units(value, mapping, scale))
                .ok_or(CustomReviewReason::InvalidAmount(role))?
        }
    };
    if role != CustomAmountRole::Fee && units == 0 {
        return Err(CustomReviewReason::ZeroPrincipal(role));
    }
    Ok(match mapping.unit {
        CustomAmountUnit::Btc | CustomAmountUnit::Sat | CustomAmountUnit::Msat => {
            CustomMoney::BtcMsat(units)
        }
        CustomAmountUnit::Usd | CustomAmountUnit::UsdCent => CustomMoney::UsdCents(units),
        CustomAmountUnit::Quote | CustomAmountUnit::QuoteMinor => CustomMoney::QuoteMinor(units),
    })
}

fn parse_units(value: &str, mapping: &CustomAmountMapping, precision: u8) -> Option<u64> {
    let magnitude = match mapping.sign {
        CustomAmountSign::Unsigned if !matches!(value.as_bytes().first(), Some(b'+' | b'-')) => {
            value
        }
        CustomAmountSign::Signed => value.strip_prefix(['-', '+']).unwrap_or(value),
        CustomAmountSign::Negative => value.strip_prefix('-')?,
        CustomAmountSign::Unsigned => return None,
    };
    let magnitude = if mapping.unit == CustomAmountUnit::Quote
        && let Some((whole, fraction)) = magnitude.split_once('.')
        && !fraction.is_empty()
    {
        if fraction.bytes().all(|digit| digit == b'0') {
            whole
        } else {
            magnitude.trim_end_matches('0')
        }
    } else {
        magnitude
    };
    let units = native_json::parse_ascii_decimal(magnitude, u32::from(precision))?;
    if mapping.sign == CustomAmountSign::Negative && units == 0 {
        return None;
    }
    Some(units)
}

const fn precision(unit: CustomAmountUnit, quote_precision: Option<u8>) -> Option<u8> {
    match unit {
        CustomAmountUnit::Btc => Some(11),
        CustomAmountUnit::Sat => Some(3),
        CustomAmountUnit::Msat | CustomAmountUnit::UsdCent | CustomAmountUnit::QuoteMinor => {
            Some(0)
        }
        CustomAmountUnit::Usd => Some(2),
        CustomAmountUnit::Quote => quote_precision,
    }
}
