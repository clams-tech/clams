#![doc = "Per-output charges and plan finishing for Liquid transactions."]
use super::{
    BTreeMap, BTreeSet, JournalId, JournalPlan, LiquidAllocation, LiquidConfirmation, LiquidError,
    LiquidPlanOutcome, LiquidPlanningFacts, LiquidReviewReason, MovementError, OutputValue,
    PostingIntent, conserves_per_wallet_asset,
};

pub(super) struct OutputCharges {
    pub(super) fee_outputs: BTreeMap<u32, OutputValue>,
    pub(super) burn_outputs: BTreeMap<u32, OutputValue>,
}
pub(super) fn output_charges(
    transaction: &LiquidPlanningFacts,
    allocation: Option<&LiquidAllocation>,
    require_all_burns: bool,
) -> Result<Option<OutputCharges>, LiquidError> {
    let fee_outputs = transaction
        .outputs
        .iter()
        .filter(|output| output.fee && output.value.is_none_or(|value| value.atoms > 0))
        .map(|output| {
            output
                .value
                .map(|value| (output.vout, value))
                .ok_or(LiquidError::Invalid("fee outputs must be explicit"))
        })
        .collect::<Result<BTreeMap<_, _>, _>>()?;
    let allocated_burn_vouts = allocation
        .into_iter()
        .flat_map(|allocation| allocation.burns.iter().map(|share| share.burn_vout))
        .collect::<BTreeSet<_>>();
    let mut burn_outputs = BTreeMap::new();
    for output in transaction.outputs.iter().filter(|output| {
        output.burn && (require_all_burns || allocated_burn_vouts.contains(&output.vout))
    }) {
        let Some(value) = output.value else {
            return Ok(None);
        };
        if value.atoms > 0 {
            burn_outputs.insert(output.vout, value);
        }
    }

    Ok(Some(OutputCharges {
        fee_outputs,
        burn_outputs,
    }))
}
pub(super) fn finish_plan(
    transaction: &LiquidPlanningFacts,
    confirmation: LiquidConfirmation,
    activity: super::super::activity::LiquidActivity,
    postings: Vec<PostingIntent>,
) -> Result<LiquidPlanOutcome, LiquidError> {
    if postings.is_empty() {
        return Ok(LiquidPlanOutcome::NoWalletValue);
    }
    if !conserves_per_wallet_asset(&postings)? {
        return Ok(LiquidPlanOutcome::NeedsReview(
            LiquidReviewReason::UnbalancedAllocation,
        ));
    }
    let id = JournalId::new(&format!(
        "liquid:{}:{}",
        transaction.network, transaction.txid
    ))
    .map_err(MovementError::from)?;
    Ok(LiquidPlanOutcome::Planned(JournalPlan::new(
        id,
        confirmation.timestamp(),
        activity.into(),
        postings,
    )))
}
