#![doc = "Decoding of River cash movements, payouts and Miscellaneous rows."]
use super::row::{Fields, magnitude};
use super::{RiverMoney, RiverMovement, RiverMovementKind, RiverReviewReason};

impl Fields<'_> {
    pub(super) fn movement(
        &self,
        kind: RiverMovementKind,
    ) -> Result<RiverMovement, RiverReviewReason> {
        let timestamp = self.timestamp()?;
        let amount = match kind {
            RiverMovementKind::Deposit => self.principal("Received")?,
            RiverMovementKind::Withdrawal => self.principal("Sent")?,
            RiverMovementKind::MiningPayout | RiverMovementKind::InterestPayout => self.payout()?,
        };
        Ok(self.movement_of(timestamp, kind, amount))
    }

    pub(super) fn miscellaneous(&self) -> Result<RiverMovement, RiverReviewReason> {
        let timestamp = self.timestamp()?;
        let (kind, amount) = self.adjustment()?;
        Ok(self.movement_of(timestamp, kind, amount))
    }

    fn movement_of(
        &self,
        timestamp: crate::Timestamp,
        kind: RiverMovementKind,
        amount: RiverMoney,
    ) -> RiverMovement {
        RiverMovement {
            timestamp,
            kind,
            amount,
            method: self.get("Method").map(str::to_owned),
            transaction_id: self.get("Transaction ID").map(str::to_owned),
        }
    }

    fn payout(&self) -> Result<RiverMoney, RiverReviewReason> {
        self.bitcoin("Received")?
            .filter(|value| *value > 0)
            .map(RiverMoney::BtcMsat)
            .ok_or_else(|| RiverReviewReason::InvalidAmount("Received Amount".into()))
    }

    fn adjustment(&self) -> Result<(RiverMovementKind, RiverMoney), RiverReviewReason> {
        let sent = self.money("Sent")?.filter(|money| magnitude(*money) > 0);
        let received = self
            .money("Received")?
            .filter(|money| magnitude(*money) > 0);
        match (sent, received) {
            (Some(amount), None) => Ok((RiverMovementKind::Withdrawal, amount)),
            (None, Some(amount)) => Ok((RiverMovementKind::Deposit, amount)),
            (Some(_), Some(_)) => Err(RiverReviewReason::ContradictoryAmounts),
            (None, None) => Err(RiverReviewReason::InvalidAmount("Sent Amount".into())),
        }
    }
}
