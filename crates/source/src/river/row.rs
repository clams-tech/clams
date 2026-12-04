#![doc = "Field access shared by every River row type."]
use super::{RiverMoney, RiverReviewReason};
use crate::csv_mapping::CsvRow;
use crate::{Timestamp, native_json};
use chrono::{DateTime, NaiveDateTime};

pub(super) struct Fields<'a>(pub(super) CsvRow<'a>);

impl Fields<'_> {
    pub(super) fn get(&self, name: &str) -> Option<&str> {
        self.0
            .field(name)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }

    pub(super) fn timestamp(&self) -> Result<Timestamp, RiverReviewReason> {
        if self.get("Reference Code").is_none() {
            return Err(RiverReviewReason::MissingReference);
        }
        if self.get("Status").is_some() {
            return Err(RiverReviewReason::UnsupportedStatus);
        }
        parse_timestamp(
            self.get("Date")
                .ok_or(RiverReviewReason::InvalidTimestamp)?,
        )
    }

    pub(super) fn money(&self, prefix: &str) -> Result<Option<RiverMoney>, RiverReviewReason> {
        let amount_name = format!("{prefix} Amount");
        let currency_name = format!("{prefix} Currency");
        let parsed = match (self.get(&amount_name), self.get(&currency_name)) {
            (None, None) => return Ok(None),
            (Some(value), Some("BTC")) => parse_decimal(value, 11).map(RiverMoney::BtcMsat),
            (Some(value), Some("USD")) => parse_decimal(value, 2).map(RiverMoney::UsdCents),
            _ => return Err(RiverReviewReason::UnsupportedCurrency(currency_name)),
        };
        parsed
            .map(Some)
            .ok_or(RiverReviewReason::InvalidAmount(amount_name))
    }

    pub(super) fn principal(&self, prefix: &str) -> Result<RiverMoney, RiverReviewReason> {
        self.money(prefix)?
            .filter(|money| magnitude(*money) > 0)
            .ok_or_else(|| RiverReviewReason::InvalidAmount(format!("{prefix} Amount")))
    }

    #[doc = "Reads a BTC amount; a zero amount in any currency, as River writes for absent fees, is none."]
    pub(super) fn bitcoin(&self, prefix: &str) -> Result<Option<u64>, RiverReviewReason> {
        match self.money(prefix)? {
            None | Some(RiverMoney::UsdCents(0)) => Ok(None),
            Some(RiverMoney::BtcMsat(value)) => Ok(Some(value)),
            Some(RiverMoney::UsdCents(_)) => Err(RiverReviewReason::UnsupportedCurrency(format!(
                "{prefix} Currency"
            ))),
        }
    }
}

pub(super) const fn magnitude(value: RiverMoney) -> u64 {
    match value {
        RiverMoney::BtcMsat(value) | RiverMoney::UsdCents(value) => value,
    }
}

pub(super) fn parse_decimal(value: &str, precision: u32) -> Option<u64> {
    native_json::parse_ascii_decimal(value, precision)
}

pub(super) fn parse_timestamp(value: &str) -> Result<Timestamp, RiverReviewReason> {
    if value
        .split_once('.')
        .is_some_and(|(_, suffix)| suffix.bytes().take_while(u8::is_ascii_digit).count() > 9)
    {
        return Err(RiverReviewReason::InvalidTimestamp);
    }
    let rfc3339 = DateTime::parse_from_rfc3339(value).map(|date| date.naive_utc());
    let naive = NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S%.f");
    let Ok(naive) = rfc3339.or(naive) else {
        return Err(RiverReviewReason::InvalidTimestamp);
    };
    let parsed = naive.and_utc();
    Ok(Timestamp::new(
        parsed.timestamp(),
        parsed.timestamp_subsec_nanos(),
    )?)
}
