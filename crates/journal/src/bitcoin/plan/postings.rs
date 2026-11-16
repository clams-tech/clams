#![doc = "Allocation classification and posting construction shared by Bitcoin plans."]
use super::{
    AccountRole, Amount, AssetId, BTreeSet, CollaborativeAllocation, ConnectionId, EntrySide,
    JournalId, JournalPlan, LineId, Ownership, PlanError, PlanOutcome, PostingIntent,
    ResolvedBitcoinTransaction, ReviewReason, SkipReason,
};

pub(super) fn classify_allocation(
    transaction: &ResolvedBitcoinTransaction,
    allocation: &CollaborativeAllocation,
) -> crate::BitcoinActivityKind {
    let paid_or_burn = allocation
        .local()
        .iter()
        .any(|item| item.paid_sats() > 0 || item.burn_sats() > 0);
    if paid_or_burn {
        return crate::BitcoinActivityKind::Send;
    }
    if allocation
        .local()
        .iter()
        .any(|item| item.received_sats() > 0)
    {
        return crate::BitcoinActivityKind::Receive;
    }
    let input_owners = transaction
        .inputs()
        .iter()
        .filter_map(|input| match input.ownership() {
            Ownership::Owned(owner) => Some(owner),
            Ownership::OutsideScope | Ownership::Unknown => None,
        })
        .collect::<BTreeSet<_>>();
    let output_owners = transaction
        .outputs()
        .iter()
        .filter_map(|output| match output.ownership() {
            Ownership::Owned(owner) => Some(owner),
            Ownership::OutsideScope | Ownership::Unknown => None,
        })
        .collect::<BTreeSet<_>>();
    if input_owners.len() == 1 && input_owners == output_owners {
        crate::BitcoinActivityKind::Consolidation
    } else {
        crate::BitcoinActivityKind::Transfer
    }
}
pub(super) fn output_total(transaction: &ResolvedBitcoinTransaction) -> Result<u64, PlanError> {
    transaction
        .outputs()
        .iter()
        .try_fold(0_u64, |total, output| {
            checked_add(total, output.amount_sats(), "output total")
        })
}
pub(super) fn checked_add(
    left: u64,
    right: u64,
    calculation: &'static str,
) -> Result<u64, PlanError> {
    left.checked_add(right)
        .ok_or(PlanError::AmountOverflow { calculation })
}
pub(super) fn posting(
    line_value: String,
    connection_id: ConnectionId,
    asset: AssetId,
    side: EntrySide,
    amount: Amount,
    account_role: AccountRole,
    activity: crate::BitcoinActivityKind,
) -> Result<PostingIntent, PlanError> {
    let line_id = LineId::new(&line_value).map_err(|source| PlanError::LineId {
        value: line_value,
        source,
    })?;
    Ok(PostingIntent::new(
        line_id,
        clams_ledger::Instrument::wallet(connection_id),
        asset,
        side,
        amount,
        account_role,
        activity.into(),
    ))
}
pub(super) fn finish_plan(
    transaction: &ResolvedBitcoinTransaction,
    activity: crate::BitcoinActivityKind,
    postings: Vec<PostingIntent>,
) -> Result<PlanOutcome, PlanError> {
    if postings.is_empty() {
        return Ok(PlanOutcome::Skipped(SkipReason::NoWalletValue));
    }
    let journal_id = JournalId::new(&format!(
        "bitcoin:{}:{}",
        transaction.network(),
        transaction.txid()
    ))
    .map_err(|source| PlanError::JournalId { source })?;
    let Some(timestamp) = transaction
        .confirmation()
        .map(super::super::Confirmation::timestamp)
    else {
        return Ok(PlanOutcome::NeedsReview(ReviewReason::Unconfirmed));
    };
    Ok(PlanOutcome::Planned(JournalPlan::new(
        journal_id,
        timestamp,
        activity.into(),
        postings,
    )))
}
