#![doc = "Decoding of River realized-sales rows as sell trades of BTC sold for USD sale proceeds."]
use super::row::{Fields, parse_decimal};
use super::{RiverMoney, RiverReviewReason, RiverTrade, RiverTradeSide};
use crate::Timestamp;
use crate::csv_mapping::DecimalFormat;
use crate::rfc3339;

impl Fields<'_> {
    pub(super) fn sale_reference(&self) -> String {
        let parts = ["Date Sold", "Amount Sold", "Bitcoin Price", "Sale Proceeds"]
            .map(|name| self.get(name).unwrap_or(""));
        format!("river-sale|{}", parts.join("|"))
    }

    pub(super) fn realized_sale(&self) -> Result<RiverTrade, RiverReviewReason> {
        let sold = self
            .get("Amount Sold")
            .and_then(|value| value.strip_prefix('\u{20bf}'))
            .and_then(|value| parse_decimal(value, 11))
            .filter(|value| *value > 0)
            .ok_or_else(|| RiverReviewReason::InvalidAmount("Amount Sold".into()))?;
        let proceeds = self
            .get("Sale Proceeds")
            .and_then(|value| usd_proceeds().canonical(value))
            .and_then(|value| parse_decimal(&value, 2))
            .filter(|value| *value > 0)
            .ok_or_else(|| RiverReviewReason::InvalidAmount("Sale Proceeds".into()))?;
        Ok(RiverTrade {
            timestamp: self.sale_timestamp()?,
            side: RiverTradeSide::Sell,
            sent: RiverMoney::BtcMsat(sold),
            received: RiverMoney::UsdCents(proceeds),
            fee: None,
            source: None,
            destination: None,
            method: None,
            transaction_id: None,
        })
    }

    fn sale_timestamp(&self) -> Result<Timestamp, RiverReviewReason> {
        let raw = self
            .get("Date Sold")
            .ok_or(RiverReviewReason::InvalidTimestamp)?;
        let Ok(naive) = rfc3339::parse_english_datetime(raw) else {
            return Err(RiverReviewReason::InvalidTimestamp);
        };
        let parsed = naive.and_utc();
        Ok(Timestamp::new(
            parsed.timestamp(),
            parsed.timestamp_subsec_nanos(),
        )?)
    }
}

fn usd_proceeds() -> DecimalFormat {
    DecimalFormat {
        prefix: "$".to_owned(),
        group_separator: Some(','),
        ..DecimalFormat::default()
    }
}
