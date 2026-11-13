#![doc = "Decoding of River buy and sell rows."]
use super::row::Fields;
use super::{RiverMoney, RiverReviewReason, RiverTrade, RiverTradeSide};

impl Fields<'_> {
    pub(super) fn trade(&self, side: RiverTradeSide) -> Result<RiverTrade, RiverReviewReason> {
        let timestamp = self.timestamp()?;
        let sent = self.principal("Sent")?;
        let received = self.principal("Received")?;
        if !matches!(
            (side, sent, received),
            (
                RiverTradeSide::Buy,
                RiverMoney::UsdCents(_),
                RiverMoney::BtcMsat(_)
            ) | (
                RiverTradeSide::Sell,
                RiverMoney::BtcMsat(_),
                RiverMoney::UsdCents(_)
            )
        ) {
            return Err(RiverReviewReason::ContradictoryAmounts);
        }
        Ok(RiverTrade {
            timestamp,
            side,
            sent,
            received,
            fee: self.money("Fee")?,
            source: self.get("Source").map(str::to_owned),
            destination: self.get("Destination").map(str::to_owned),
            method: self.get("Method").map(str::to_owned),
            transaction_id: self.get("Transaction ID").map(str::to_owned),
        })
    }
}
