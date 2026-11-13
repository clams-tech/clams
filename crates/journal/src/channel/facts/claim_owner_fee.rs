#![doc = "Validation of claim owners against fee facts."]
use super::{
    ClaimAccounting, FeeAllocation, FeeSource, InputDisposition, InputRole, LifecycleFactsError,
    ResolvedBitcoinTransaction, checked_sum,
};

pub(super) fn validate_claim_owner(
    transaction: &ResolvedBitcoinTransaction,
    inputs: &[InputDisposition],
    allocations: &[FeeAllocation],
) -> Result<(), LifecycleFactsError> {
    for allocation in allocations {
        let FeeSource::ClaimOwner(owner) = allocation.source else {
            continue;
        };
        let invalid = || LifecycleFactsError::InvalidResolutionFeeOwner { owner };
        if allocations.iter().any(|fee| {
            matches!(fee.source, FeeSource::Claim { owner: claim_owner, .. } if claim_owner == owner)
        }) {
            return Err(invalid());
        }
        let mut amounts = Vec::new();
        for (input, fact) in inputs.iter().zip(transaction.inputs()) {
            match input.role {
                InputRole::Claim {
                    owner: claim_owner,
                    accounting: ClaimAccounting::Recognized,
                    ..
                } if claim_owner == owner => amounts.push(fact.amount_sats()),
                InputRole::Wallet(_) => {}
                InputRole::Funding(_)
                | InputRole::Claim { .. }
                | InputRole::Penalty { .. }
                | InputRole::External
                | InputRole::Unknown => return Err(invalid()),
            }
        }
        if amounts.is_empty() {
            return Err(invalid());
        }
        let Some(amounts) = amounts.into_iter().collect::<Option<Vec<_>>>() else {
            continue;
        };
        let input_msats = checked_sum(amounts, "aggregate claim fee inputs")?
            .checked_mul(1_000)
            .ok_or(LifecycleFactsError::AmountOverflow {
                calculation: "aggregate claim input millisatoshis",
            })?;
        let allocated_msats = checked_sum(
            allocations
                .iter()
                .filter_map(|fee| (fee.source == allocation.source).then_some(fee.amount_msats)),
            "aggregate claim fee allocations",
        )?;
        if allocated_msats > input_msats {
            return Err(LifecycleFactsError::ClaimOwnerFeeExceedsInputs {
                owner,
                input_msats,
                allocated_msats,
            });
        }
    }
    Ok(())
}
