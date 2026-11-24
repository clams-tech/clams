#![doc = "Composition of mapped fiat or stablecoin balance movements and Bitcoin payouts."]

use super::trade::{quantity, quote_binding, valid_money_binding};
use super::{
    CustomCompositionError, CustomCompositionReview as Review, CustomRowComposition,
    CustomStatementContext, review, timestamp,
};
use clams_journal::transfer::{ManagedMovement, ManagedMovementInput, ManagedMovementKind};
use clams_source::custom::{CustomMovement, CustomMovementKind};

pub(super) fn compose(
    value: &CustomMovement,
    source_id: &str,
    context: &CustomStatementContext,
    revision: u64,
) -> Result<CustomRowComposition, CustomCompositionError> {
    if value.kind.is_bitcoin() != value.amount.is_bitcoin() {
        return Ok(review(Review::InvalidAssetBinding));
    }
    if !value.kind.is_bitcoin() {
        if quote_binding(&value.amount, context).is_none() {
            return Ok(review(Review::MissingUsdBinding));
        }
        if !valid_money_binding(&value.amount, context) {
            return Ok(review(Review::InvalidAssetBinding));
        }
    }
    if value.amount.is_zero() {
        return Ok(review(Review::ContradictoryAmounts));
    }
    let Some(settled_at) = timestamp(value.timestamp) else {
        return Ok(review(Review::InvalidTimestamp));
    };
    let quantity = quantity(&value.amount, context)?;
    Ok(CustomRowComposition::Movement(ManagedMovement::try_from(
        ManagedMovementInput {
            source_id: source_id.to_owned(),
            wallet_id: context.owned_connection.to_string(),
            revision,
            settled_at: settled_at.to_rfc3339(),
            kind: match value.kind {
                CustomMovementKind::Deposit => ManagedMovementKind::Deposit,
                CustomMovementKind::Withdrawal => ManagedMovementKind::Withdrawal,
                CustomMovementKind::InterestPayout => ManagedMovementKind::InterestPayout,
                CustomMovementKind::MiningPayout => ManagedMovementKind::MiningPayout,
            },
            asset_id: quantity.asset_id,
            amount: quantity.amount,
            precision: quantity.precision,
        },
    )?))
}
