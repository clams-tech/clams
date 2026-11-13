#![doc = "Posting plan for a resolved Liquid transaction."]
use super::{
    AccountRole, AssetId, BTreeMap, BTreeSet, ConnectionId, EntrySide, JournalId, JournalPlan,
    LiquidAllocation, LiquidAssetBinding, LiquidAssetId, LiquidConfirmation, LiquidError,
    LiquidOwnership, LiquidPlanOutcome, LiquidPlanningFacts, LiquidReviewReason, MovementError,
    OutputValue, PostingIntent, append_allocated_burns, append_allocated_fees, bindings_for,
    conserves_per_wallet_asset, post,
};

pub(super) fn plan_transaction_facts(
    transaction: &LiquidPlanningFacts,
    asset_bindings: &[LiquidAssetBinding],
    allocation: Option<&LiquidAllocation>,
) -> Result<LiquidPlanOutcome, LiquidError> {
    let bindings = bindings_for(transaction.network, asset_bindings)?;
    let participants = match participants(transaction, allocation) {
        Ok(participants) => participants,
        Err(outcome) => return Ok(outcome),
    };
    let Participants {
        funding_wallets,
        local_wallets,
        owned_output_wallets,
        has_external_funding,
        has_owned_issuance,
        confirmation,
    } = participants;
    let activity = classify_activity(
        transaction,
        allocation,
        &funding_wallets,
        &owned_output_wallets,
        has_owned_issuance,
    );
    let fee_activity = if activity == super::activity::LiquidActivity::Peg {
        super::activity::LiquidActivity::Send
    } else {
        activity
    };
    let mut postings = Vec::new();
    append_owned(transaction, &bindings, activity, &mut postings)?;

    let Some(OutputCharges {
        fee_outputs,
        burn_outputs,
    }) = output_charges(
        transaction,
        allocation,
        !funding_wallets.is_empty() && !has_external_funding,
    )?
    else {
        return Ok(LiquidPlanOutcome::NeedsReview(
            LiquidReviewReason::MissingOpening,
        ));
    };
    if let Some(allocation) = allocation {
        append_allocated_fees(
            &mut postings,
            allocation,
            &fee_outputs,
            &funding_wallets,
            !has_external_funding,
            &bindings,
            fee_activity,
        )?;
        append_allocated_burns(
            &mut postings,
            allocation,
            &burn_outputs,
            &funding_wallets,
            !has_external_funding,
            &bindings,
        )?;
        append_allocated_principal(allocation, &local_wallets, &bindings, &mut postings)?;
    } else if funding_wallets.is_empty() {
        append_receipts(transaction, &bindings, &mut postings)?;
    } else {
        let sender = *funding_wallets
            .first()
            .ok_or(LiquidError::Invalid("missing funding wallet"))?;
        append_sender_charges(
            sender,
            &fee_outputs,
            &burn_outputs,
            &bindings,
            fee_activity,
            &mut postings,
        )?;
        append_owned_transfers(transaction, sender, &bindings, &mut postings)?;
        append_external_outputs(transaction, sender, &bindings, &mut postings)?;
        append_blinded_sends(transaction, sender, &bindings, &mut postings)?;
    }

    finish_plan(transaction, confirmation, activity, postings)
}

#[doc = r" Charges unallocated fee and burn outputs to the single funding wallet."]
fn append_sender_charges(
    sender: ConnectionId,
    fee_outputs: &BTreeMap<u32, OutputValue>,
    burn_outputs: &BTreeMap<u32, OutputValue>,
    bindings: &BTreeMap<LiquidAssetId, AssetId>,
    activity: super::activity::LiquidActivity,
    postings: &mut Vec<PostingIntent>,
) -> Result<(), LiquidError> {
    for (vout, value) in fee_outputs {
        postings.push(post(
            &format!("fee:{vout}"),
            sender,
            *value,
            EntrySide::Debit,
            AccountRole::Fee,
            bindings,
            activity,
        )?);
    }
    for (vout, value) in burn_outputs {
        postings.push(post(
            &format!("burn:{vout}"),
            sender,
            *value,
            EntrySide::Debit,
            AccountRole::Burn,
            bindings,
            super::activity::LiquidActivity::Send,
        )?);
    }
    Ok(())
}

mod owned_postings;
use owned_postings::append_owned;

mod principal_postings;
use principal_postings::{
    append_allocated_principal, append_external_outputs, append_owned_transfers, append_receipts,
};

mod blinded_sends;
use blinded_sends::append_blinded_sends;

mod participants;
use participants::{Participants, classify_activity, participants};

mod charges;
use charges::{OutputCharges, finish_plan, output_charges};
