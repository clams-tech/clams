#![doc = r" Explicit chain selection preserves the complete competing-candidate snapshot."]

mod types;
pub use types::*;

use super::{
    BitcoinSpendCheck, BitcoinSpendEvidence, BitcoinSpendIssue, BitcoinSpendLimits, InputSpendSet,
    check_transaction_spends,
};

#[doc = r" Applies an explicit current-chain assertion to a complete retained spend set."]
#[doc = r""]
#[doc = r" This does not discover a winning transaction or verify Bitcoin consensus."]
#[doc = r" The caller supplies and retains independently acquired inclusion and active-tip"]
#[doc = r" evidence. The selected transaction must have that exact confirmation. Unknown"]
#[doc = r" completeness, missing sets and missing current observations remain reviews."]
#[doc = r""]
#[doc = r" Retain the returned full observed evidence and assertion with any accounting"]
#[doc = r" using `selected()`. No observation is removed from that audit. A later source"]
#[doc = r" revision, candidate change or reorg needs a fresh assertion and explicit replay."]
#[doc = r" The returned owned evidence uses at most twice the supplied set/candidate bounds."]
#[doc = r" As with `check_transaction_spends`, callers first bound raw transaction bytes."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error for malformed spend evidence or inconsistent transaction,"]
#[doc = r" confirmation and tip assertions."]
pub fn prepare_active_chain_spends(
    request: ActiveChainSpendRequest<'_>,
    limits: BitcoinSpendLimits,
) -> Result<ActiveChainSpendOutcome, ActiveChainSpendError> {
    let check = check_transaction_spends(
        request.transaction,
        request.snapshot,
        request.network,
        request.spends,
        limits,
    )?;
    let assertion = request.assertion;
    if request.transaction.is_coinbase()
        || assertion.transaction != request.transaction.compute_txid()
        || assertion.confirmation != request.confirmation
        || assertion.evidence == *request.snapshot
        || assertion.tip_height < request.confirmation.height()
        || (assertion.tip_height == request.confirmation.height()
            && assertion.tip_hash != request.confirmation.block_hash())
    {
        return Err(ActiveChainSpendError::ChainBinding);
    }
    if let BitcoinSpendCheck::NeedsReview(issues) = check
        && issues
            .iter()
            .any(|issue| !matches!(issue, BitcoinSpendIssue::ConflictingSpends { .. }))
    {
        return Ok(ActiveChainSpendOutcome::NeedsReview(issues));
    }
    let sets = request
        .spends
        .sets()
        .iter()
        .map(|set| {
            InputSpendSet::new(
                set.outpoint(),
                set.completeness(),
                set.candidates()
                    .iter()
                    .filter(|candidate| candidate.txid() == assertion.transaction)
                    .cloned()
                    .collect(),
            )
        })
        .collect();
    let selected = BitcoinSpendEvidence::new(request.snapshot.clone(), request.network, sets);
    Ok(ActiveChainSpendOutcome::Selected(Box::new(
        SelectedActiveChainSpends {
            observed: request.spends.clone(),
            assertion: assertion.clone(),
            selected,
        },
    )))
}

