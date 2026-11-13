#![doc = "Public entry point that plans a Liquid transaction into postings."]
use super::{
    AccountRole, Amount, AssetId, BTreeMap, ConnectionId, Custody, EntrySide, Holding,
    LiquidAllocation, LiquidAssetBinding, LiquidAssetId, LiquidError, LiquidPlanOutcome,
    LiquidPlanningFacts, OutputValue, PostingIntent, Quantity, binding, movement,
    plan_transaction_facts,
};

pub(super) fn post(
    id: &str,
    wallet: ConnectionId,
    value: OutputValue,
    side: EntrySide,
    role: AccountRole,
    bindings: &BTreeMap<LiquidAssetId, AssetId>,
    activity: super::activity::LiquidActivity,
) -> Result<PostingIntent, LiquidError> {
    Ok(movement::intent(
        id,
        Holding {
            wallet,
            custody: Custody::Liquid,
            quantity: Quantity {
                asset: binding(value.asset, bindings)?,
                amount: Amount::from_sats(value.atoms),
            },
        },
        side,
        role,
        activity.into(),
    )?)
}
#[doc = r" Plans exact acquired Liquid facts without choosing account IDs or accessing viewing keys."]
#[doc = r""]
#[doc = r" Fees and burns bind to actual outputs. The finished plan conserves every"]
#[doc = r" `(wallet, ledger asset)` independently."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns an error for conflicting bindings or invalid allocation facts."]
pub fn plan_liquid_transaction(
    transaction: &LiquidPlanningFacts,
    asset_bindings: &[LiquidAssetBinding],
    allocation: Option<&LiquidAllocation>,
) -> Result<LiquidPlanOutcome, LiquidError> {
    if transaction
        .inputs
        .iter()
        .any(|input| input.has_issuance && input.issued.is_empty())
    {
        return Ok(LiquidPlanOutcome::NeedsReview(
            super::LiquidReviewReason::MissingOpening,
        ));
    }
    plan_transaction_facts(transaction, asset_bindings, allocation)
}
