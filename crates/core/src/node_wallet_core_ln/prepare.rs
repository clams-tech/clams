#![doc = "Entry point preparing Core Lightning node-wallet lifecycle transactions."]
use bitcoin::Txid;
use clams_ledger::{DateTime, Utc};
use clams_source::movements::{MovementAccount, NativeMovementRecord};

use super::types::{CoreLnLifecycle, CoreLnLifecycleError, CoreLnLifecycleFacts, CoreLnReview};

#[doc = r" Decides one Core Lightning transaction from node-wallet facts."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error for unrepresentable timestamps, overflow, or journal"]
#[doc = r" identity failures. Unresolved facts return [`CoreLnLifecycle::NeedsReview`]."]
pub fn prepare_node_wallet_core_ln(
    facts: CoreLnLifecycleFacts<'_>,
) -> Result<CoreLnLifecycle, CoreLnLifecycleError> {
    let txid = facts.transaction.compute_txid();
    if facts.block_height.is_none_or(|height| height == 0) {
        return Ok(CoreLnLifecycle::Pending);
    }
    let moves = related_moves(facts.chain_moves, txid);
    if moves
        .iter()
        .any(|record| record.primary_tag() == "channel_open" && created_by(record, txid))
    {
        return Ok(CoreLnLifecycle::NotApplicable);
    }
    if !included(facts) {
        return Ok(CoreLnLifecycle::NeedsReview(
            CoreLnReview::InclusionUnavailable,
        ));
    }
    let closes = moves
        .iter()
        .copied()
        .filter(|record| record.primary_tag() == "channel_close" && spent_by(record, txid))
        .collect::<Vec<_>>();
    match closes.as_slice() {
        [] if moves.iter().any(|record| is_penalty(record.primary_tag())) => Ok(
            CoreLnLifecycle::NeedsReview(CoreLnReview::PenaltyUnsupported),
        ),
        [] => match super::claim_spend::prepare(facts, txid, &moves)? {
            Some(decided) => Ok(decided),
            None => match super::wallet_withdrawal(
                facts.network,
                facts.node,
                facts.asset,
                txid,
                Some(facts.transaction),
                facts.chain_moves,
                facts.tip_height.unwrap_or_default(),
            )? {
                Some((plan, _)) => Ok(CoreLnLifecycle::Planned {
                    plan,
                    claims: crate::node_wallet_claims::NodeWalletClaims::default(),
                }),
                None => super::receipt::prepare(facts, txid, &moves),
            },
        },
        [close] => super::close::prepare(facts, txid, close, &moves),
        _ => Ok(CoreLnLifecycle::NeedsReview(
            CoreLnReview::MultipleCloseMovements,
        )),
    }
}

#[doc = r" A movement naming a spender belongs to that spender, not to the"]
#[doc = r" transaction that created the spent outpoint."]
fn related_moves(moves: &[NativeMovementRecord], txid: Txid) -> Vec<&NativeMovementRecord> {
    moves
        .iter()
        .filter(|record| {
            spent_by(record, txid)
                || (created_by(record, txid)
                    && record
                        .chain()
                        .is_some_and(|chain| chain.spending_txid().is_none()))
        })
        .collect()
}

pub(super) fn created_by(record: &NativeMovementRecord, txid: Txid) -> bool {
    record
        .chain()
        .is_some_and(|chain| chain.utxo().txid == txid)
}

pub(super) fn spent_by(record: &NativeMovementRecord, txid: Txid) -> bool {
    record
        .chain()
        .is_some_and(|chain| chain.spending_txid() == Some(txid))
}

pub(super) fn wallet_spends(
    facts: CoreLnLifecycleFacts<'_>,
    moves: &[&NativeMovementRecord],
    txid: Txid,
) -> bool {
    facts
        .transaction
        .input
        .iter()
        .any(|input| facts.wallet_outputs.contains(&input.previous_output))
        || moves.iter().any(|record| {
            record.account() == &MovementAccount::Wallet
                && record.primary_tag() == "withdrawal"
                && spent_by(record, txid)
        })
}

pub(super) fn timestamp(
    record: &NativeMovementRecord,
) -> Result<DateTime<Utc>, CoreLnLifecycleError> {
    let seconds = i64::try_from(record.timestamp())?;
    DateTime::<Utc>::from_timestamp(seconds, 0)
        .filter(|time| time.timestamp() > 0)
        .ok_or(CoreLnLifecycleError::Timestamp)
}

fn included(facts: CoreLnLifecycleFacts<'_>) -> bool {
    matches!(
        (facts.block_height, facts.tip_height),
        (Some(height), Some(tip)) if height > 0 && height <= tip
    )
}

fn is_penalty(tag: &str) -> bool {
    matches!(tag, "penalty" | "penalized" | "stolen" | "to_miner")
}
