#![doc = "Preparation of Core Lightning plain deposit receipts."]
use bitcoin::Txid;
use clams_journal::bitcoin::{PlanOutcome, plan_node_wallet_external_receipt_at};
use clams_source::movements::{MovementAccount, NativeMovementRecord};

use crate::node_wallet_claims::NodeWalletClaims;

use super::prepare::{created_by, timestamp, wallet_spends};
use super::types::{CoreLnLifecycle, CoreLnLifecycleError, CoreLnLifecycleFacts};
use super::value::whole_sats;

#[doc = r" A receipt is the plain wallet deposits the node reports for this"]
#[doc = r" transaction, at the node's own deposit time."]
pub(super) fn prepare(
    facts: CoreLnLifecycleFacts<'_>,
    txid: Txid,
    moves: &[&NativeMovementRecord],
) -> Result<CoreLnLifecycle, CoreLnLifecycleError> {
    if wallet_spends(facts, moves, txid)
        || moves.iter().any(|record| !is_plain_deposit(record, txid))
    {
        return Ok(CoreLnLifecycle::NotApplicable);
    }
    let mut amount_sats = 0_u64;
    for sats in moves
        .iter()
        .filter_map(|record| whole_sats(record.credit_msat()))
    {
        amount_sats = amount_sats
            .checked_add(sats)
            .ok_or(CoreLnLifecycleError::AmountOverflow)?;
    }
    let Some(deposit) = moves.first().filter(|_| amount_sats > 0) else {
        return Ok(CoreLnLifecycle::NotNodeActivity);
    };
    let planned = plan_node_wallet_external_receipt_at(
        facts.network,
        txid,
        facts.node,
        facts.asset,
        timestamp(deposit)?,
        amount_sats,
    )
    .map_err(|error| CoreLnLifecycleError::Plan(error.to_string()))?;
    let PlanOutcome::Planned(plan) = planned else {
        return Ok(CoreLnLifecycle::NotNodeActivity);
    };
    Ok(CoreLnLifecycle::Planned {
        plan,
        claims: NodeWalletClaims::default(),
    })
}

fn is_plain_deposit(record: &NativeMovementRecord, txid: Txid) -> bool {
    record.account() == &MovementAccount::Wallet
        && record.primary_tag() == "deposit"
        && created_by(record, txid)
        && record
            .chain()
            .is_some_and(|chain| chain.originating_account().is_none())
}
