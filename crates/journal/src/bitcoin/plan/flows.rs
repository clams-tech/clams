#![doc = "Posting flows for Bitcoin receives, ordinary spends and allocated spends."]
use super::{
    AccountRole, Amount, AssetId, CollaborativeAllocation, ConnectionId, EntrySide, OutputPurpose,
    Ownership, PlanError, PlanOutcome, PostingIntent, ResolvedBitcoinTransaction, ReviewReason,
    classify_allocation, finish_plan, posting,
};

use crate::bitcoin::derive_collaborative_allocation;

pub(super) fn plan_receive(
    transaction: &ResolvedBitcoinTransaction,
    asset: AssetId,
    activity: crate::BitcoinActivityKind,
) -> Result<PlanOutcome, PlanError> {
    let mut postings = Vec::with_capacity(transaction.outputs().len().saturating_mul(2));
    for output in transaction.outputs() {
        let Ownership::Owned(owner) = output.ownership() else {
            continue;
        };
        if output.amount_sats() == 0 || output.purpose() == OutputPurpose::Burn {
            continue;
        }
        let amount = Amount::from_sats(output.amount_sats());
        postings.push(posting(
            format!("output:{}:wallet", output.vout()),
            owner,
            asset,
            EntrySide::Debit,
            amount,
            AccountRole::WalletAsset,
            activity,
        )?);
        postings.push(posting(
            crate::bitcoin::output_counterparty_line(output.vout()),
            owner,
            asset,
            EntrySide::Credit,
            amount,
            AccountRole::Counterparty,
            activity,
        )?);
    }
    finish_plan(transaction, activity, postings)
}
pub(super) fn plan_ordinary_spend(
    transaction: &ResolvedBitcoinTransaction,
    asset: AssetId,
) -> Result<PlanOutcome, PlanError> {
    match super::ordinary::spend_flow(transaction)? {
        Ok(Some(spend)) => plan_spend_flow(transaction, asset, spend),
        Ok(None) => plan_receive(transaction, asset, crate::BitcoinActivityKind::Receive),
        Err(reason) => {
            if matches!(reason, ReviewReason::ExternalCoInput { .. })
                && let Some(allocation) = derive_collaborative_allocation(
                    transaction.inputs(),
                    transaction.outputs(),
                    transaction.provenance().coinbase_disposition(),
                    transaction.ownership_scope(),
                )?
            {
                return plan_allocated(transaction, asset, &allocation);
            }
            Ok(PlanOutcome::NeedsReview(reason))
        }
    }
}
pub(super) fn plan_spend_flow(
    transaction: &ResolvedBitcoinTransaction,
    asset: AssetId,
    spend: super::ordinary::SpendFlow,
) -> Result<PlanOutcome, PlanError> {
    let sender = spend.sender;
    let fee_sats = spend.fee_sats;
    let activity = classify_ordinary_spend(transaction, sender);
    let mut postings = wallet_postings(transaction, asset, activity)?;
    for output in transaction.outputs() {
        if output.amount_sats() == 0 {
            continue;
        }
        match output.purpose() {
            OutputPurpose::Burn => postings.push(posting(
                format!("output:{}:burn", output.vout()),
                sender,
                asset,
                EntrySide::Debit,
                Amount::from_sats(output.amount_sats()),
                AccountRole::Burn,
                crate::BitcoinActivityKind::Send,
            )?),
            OutputPurpose::Ordinary if output.ownership() == Ownership::OutsideScope => {
                postings.push(posting(
                    crate::bitcoin::output_counterparty_line(output.vout()),
                    sender,
                    asset,
                    EntrySide::Debit,
                    Amount::from_sats(output.amount_sats()),
                    AccountRole::Counterparty,
                    crate::BitcoinActivityKind::Send,
                )?);
            }
            OutputPurpose::Ordinary | OutputPurpose::Unknown | OutputPurpose::Specialized(_) => {}
        }
    }
    if fee_sats > 0 {
        postings.push(posting(
            "fee".to_owned(),
            sender,
            asset,
            EntrySide::Debit,
            Amount::from_sats(fee_sats),
            AccountRole::Fee,
            activity,
        )?);
    }
    finish_plan(transaction, activity, postings)
}
pub(super) fn plan_allocated(
    transaction: &ResolvedBitcoinTransaction,
    asset: AssetId,
    allocation: &CollaborativeAllocation,
) -> Result<PlanOutcome, PlanError> {
    let activity = classify_allocation(transaction, allocation);
    let mut postings = wallet_postings(transaction, asset, activity)?;
    for item in allocation.local() {
        let stem = format!("allocation:wallet:{}", item.owner());
        if item.received_sats() > 0 {
            postings.push(posting(
                format!("{stem}:received"),
                item.owner(),
                asset,
                EntrySide::Credit,
                Amount::from_sats(item.received_sats()),
                AccountRole::Counterparty,
                crate::BitcoinActivityKind::Receive,
            )?);
        }
        if item.paid_sats() > 0 {
            postings.push(posting(
                format!("{stem}:paid"),
                item.owner(),
                asset,
                EntrySide::Debit,
                Amount::from_sats(item.paid_sats()),
                AccountRole::Counterparty,
                crate::BitcoinActivityKind::Send,
            )?);
        }
        if item.fee_sats() > 0 {
            postings.push(posting(
                format!("{stem}:fee"),
                item.owner(),
                asset,
                EntrySide::Debit,
                Amount::from_sats(item.fee_sats()),
                AccountRole::Fee,
                activity,
            )?);
        }
        if item.burn_sats() > 0 {
            postings.push(posting(
                format!("{stem}:burn"),
                item.owner(),
                asset,
                EntrySide::Debit,
                Amount::from_sats(item.burn_sats()),
                AccountRole::Burn,
                crate::BitcoinActivityKind::Send,
            )?);
        }
    }
    finish_plan(transaction, activity, postings)
}
pub(super) fn wallet_postings(
    transaction: &ResolvedBitcoinTransaction,
    asset: AssetId,
    activity: crate::BitcoinActivityKind,
) -> Result<Vec<PostingIntent>, PlanError> {
    let mut postings = Vec::with_capacity(
        transaction
            .inputs()
            .len()
            .saturating_add(transaction.outputs().len()),
    );
    for input in transaction.inputs() {
        let Ownership::Owned(owner) = input.ownership() else {
            continue;
        };
        let Some(amount_sats) = input.amount_sats() else {
            return Err(PlanError::AmountOverflow {
                calculation: "missing owned input value",
            });
        };
        if amount_sats == 0 {
            continue;
        }
        postings.push(posting(
            format!("input:{}:wallet", input.previous_output()),
            owner,
            asset,
            EntrySide::Credit,
            Amount::from_sats(amount_sats),
            AccountRole::WalletAsset,
            activity,
        )?);
    }
    for output in transaction.outputs() {
        let Ownership::Owned(owner) = output.ownership() else {
            continue;
        };
        if output.amount_sats() == 0 || output.purpose() == OutputPurpose::Burn {
            continue;
        }
        postings.push(posting(
            format!("output:{}:wallet", output.vout()),
            owner,
            asset,
            EntrySide::Debit,
            Amount::from_sats(output.amount_sats()),
            AccountRole::WalletAsset,
            activity,
        )?);
    }
    Ok(postings)
}
pub(super) fn classify_ordinary_spend(
    transaction: &ResolvedBitcoinTransaction,
    sender: ConnectionId,
) -> crate::BitcoinActivityKind {
    if transaction.outputs().iter().any(|output| {
        output.amount_sats() > 0
            && (output.purpose() == OutputPurpose::Burn
                || output.ownership() == Ownership::OutsideScope)
    }) {
        crate::BitcoinActivityKind::Send
    } else if transaction.outputs().iter().any(|output| {
        output.amount_sats() > 0
            && matches!(output.ownership(), Ownership::Owned(owner) if owner != sender)
    }) {
        crate::BitcoinActivityKind::Transfer
    } else {
        crate::BitcoinActivityKind::Consolidation
    }
}
