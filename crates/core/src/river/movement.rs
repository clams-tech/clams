#![doc = "Composition of River cash movements, payouts and balance adjustments."]
use super::trade::quantity;
use super::{
    RiverCompositionError, RiverCompositionReview as Review, RiverRowComposition,
    RiverStatementContext, review, source_id,
};
use clams_journal::transfer::{ManagedMovement, ManagedMovementInput, ManagedMovementKind};
use clams_ledger::{DateTime, Utc};
use clams_source::river::{RiverMovement, RiverMovementKind, RiverRow};

pub(super) fn compose(
    row: &RiverRow,
    movement: &RiverMovement,
    context: &RiverStatementContext,
    revision: u64,
) -> Result<RiverRowComposition, RiverCompositionError> {
    let source_id = match source_id(row) {
        Ok(source_id) => source_id,
        Err(reason) => return Ok(review(reason)),
    };
    let Some(quantity) = quantity(movement.amount, context) else {
        return Ok(review(Review::InvalidTradeBinding));
    };
    let Some(timestamp) = DateTime::<Utc>::from_timestamp(
        movement.timestamp.seconds(),
        movement.timestamp.nanoseconds(),
    ) else {
        return Ok(review(Review::InvalidTimestamp));
    };
    Ok(RiverRowComposition::Movement(ManagedMovement::try_from(
        ManagedMovementInput {
            source_id,
            wallet_id: context.owned_connection.to_string(),
            revision,
            settled_at: timestamp.to_rfc3339(),
            kind: match movement.kind {
                RiverMovementKind::Deposit => ManagedMovementKind::Deposit,
                RiverMovementKind::Withdrawal => ManagedMovementKind::Withdrawal,
                RiverMovementKind::MiningPayout => ManagedMovementKind::MiningPayout,
                RiverMovementKind::InterestPayout => ManagedMovementKind::InterestPayout,
            },
            asset_id: quantity.asset_id,
            amount: quantity.amount,
            precision: quantity.precision,
            fee: None,
        },
    )?))
}
