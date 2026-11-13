#![doc = "Dispatch of one Account Activity record to its row type by native transaction type."]
use super::row::Fields;
use super::{
    RiverDirection, RiverMovementKind, RiverReviewReason, RiverRowOutcome, RiverTradeSide,
};

enum Kind {
    Trade(RiverTradeSide),
    Transfer(RiverDirection),
    Movement(RiverMovementKind),
    Miscellaneous,
    InternalTransfer,
}

fn kind(name: &str) -> Option<Kind> {
    Some(match name {
        "buy" => Kind::Trade(RiverTradeSide::Buy),
        "sell" => Kind::Trade(RiverTradeSide::Sell),
        "receive" => Kind::Transfer(RiverDirection::Receive),
        "send" => Kind::Transfer(RiverDirection::Send),
        "interest payout" => Kind::Movement(RiverMovementKind::InterestPayout),
        "mining payout" => Kind::Movement(RiverMovementKind::MiningPayout),
        "cash deposit" => Kind::Movement(RiverMovementKind::Deposit),
        "cash withdrawal" => Kind::Movement(RiverMovementKind::Withdrawal),
        "miscellaneous" => Kind::Miscellaneous,
        "internal transfer" => Kind::InternalTransfer,
        _ => return None,
    })
}

impl Fields<'_> {
    pub(super) fn reference(&self, realized_sales: bool) -> Option<String> {
        if realized_sales {
            Some(self.sale_reference())
        } else {
            self.get("Reference Code").map(str::to_owned)
        }
    }

    pub(super) fn outcome(
        &self,
        realized_sales: bool,
    ) -> Result<RiverRowOutcome, RiverReviewReason> {
        if realized_sales {
            return self.realized_sale().map(RiverRowOutcome::Trade);
        }
        let name = self
            .get("Transaction Type")
            .unwrap_or("")
            .to_ascii_lowercase();
        match kind(&name).ok_or(RiverReviewReason::UnsupportedType(name))? {
            Kind::Trade(side) => self.trade(side).map(RiverRowOutcome::Trade),
            Kind::Transfer(direction) => self.transfer(direction).map(RiverRowOutcome::Supported),
            Kind::Movement(kind) => self.movement(kind).map(RiverRowOutcome::Movement),
            Kind::Miscellaneous => self.miscellaneous().map(RiverRowOutcome::Movement),
            Kind::InternalTransfer => Ok(RiverRowOutcome::InternalTransfer),
        }
    }
}
