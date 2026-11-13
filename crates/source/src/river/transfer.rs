#![doc = "Decoding of River bitcoin receipts and sends."]
use super::{RiverDirection, RiverReviewReason, RiverTransfer, row::Fields};

impl Fields<'_> {
    pub(super) fn transfer(
        &self,
        direction: RiverDirection,
    ) -> Result<RiverTransfer, RiverReviewReason> {
        let timestamp = self.timestamp()?;
        let (principal, opposite) = match direction {
            RiverDirection::Receive => ("Received", "Sent"),
            RiverDirection::Send => ("Sent", "Received"),
        };
        let amount_msat = self
            .bitcoin(principal)?
            .filter(|value| *value > 0)
            .ok_or_else(|| RiverReviewReason::InvalidAmount(format!("{principal} Amount")))?;
        if self.bitcoin(opposite)?.is_some_and(|value| value != 0) {
            return Err(RiverReviewReason::ContradictoryAmounts);
        }
        Ok(RiverTransfer {
            timestamp,
            direction,
            amount_msat,
            fee_msat: self.bitcoin("Fee")?.unwrap_or(0),
            method: self.get("Method").map(str::to_owned),
            destination: self.get("Destination").map(str::to_owned),
            transaction_id: self.get("Transaction ID").map(str::to_owned),
        })
    }
}
