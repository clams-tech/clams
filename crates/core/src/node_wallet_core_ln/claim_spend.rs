#![doc = "Preparation of Core Lightning claim spends from node records."]
use bitcoin::{OutPoint, Txid};
use clams_journal::channel::{
    NodeWalletClaim, NodeWalletClaimSpend, NodeWalletClaimSpendKind, NodeWalletClaimSpendOutcome,
    plan_node_wallet_claim_spend,
};
use clams_source::movements::{MovementAccount, NativeMovementRecord};

use crate::node_wallet_claims::NodeWalletClaims;

use super::prepare::{created_by, spent_by, timestamp};
use super::types::{CoreLnLifecycle, CoreLnLifecycleError, CoreLnLifecycleFacts, CoreLnReview};
use super::value::whole_sats;

type Reviewed<T> = Result<T, CoreLnReview>;
type Outputs = Vec<(OutPoint, u64)>;

struct Inputs<'a> {
    claims: Outputs,
    wallet: Outputs,
    anchors: Vec<OutPoint>,
    first: Option<&'a NativeMovementRecord>,
}

#[doc = r" Plans a transaction spending channel claims or a close anchor, or returns"]
#[doc = r" none when it spends neither. Every input must be a consumed claim, a wallet"]
#[doc = r" withdrawal or an anchor. Outputs identify wallet deposits or continuation"]
#[doc = r" claims. Unattributed anchor-child outputs keep the wallet outflow in clearing."]
pub(super) fn prepare(
    facts: CoreLnLifecycleFacts<'_>,
    txid: Txid,
    moves: &[&NativeMovementRecord],
) -> Result<Option<CoreLnLifecycle>, CoreLnLifecycleError> {
    let inputs = spent_inputs(facts, txid, moves);
    if inputs.claims.is_empty() && inputs.anchors.is_empty() {
        return Ok(None);
    }
    let Some(first) = inputs.first else {
        return Ok(Some(CoreLnLifecycle::NotNodeActivity));
    };
    if let Some(index) = unexplained_input(facts, &inputs) {
        return Ok(Some(CoreLnLifecycle::NeedsReview(
            CoreLnReview::ClaimSpendInputUnexplained { index },
        )));
    }
    let anchor = inputs.claims.is_empty() && !inputs.anchors.is_empty();
    let (wallet_outputs, continuations, unresolved) =
        match created_outputs(facts, txid, moves, anchor) {
            Ok(outputs) => outputs,
            Err(review) => return Ok(Some(CoreLnLifecycle::NeedsReview(review))),
        };
    let justice = justice_claims(facts, &inputs.claims);
    let kind = if justice == inputs.claims.len() && justice > 0 && continuations.is_empty() {
        NodeWalletClaimSpendKind::Penalty
    } else if justice > 0 {
        return Ok(Some(CoreLnLifecycle::NeedsReview(
            CoreLnReview::PenaltyUnsupported,
        )));
    } else if unresolved {
        NodeWalletClaimSpendKind::UnallocatedAnchor
    } else if inputs.claims.is_empty() {
        NodeWalletClaimSpendKind::Anchor
    } else if continuations.is_empty() {
        NodeWalletClaimSpendKind::Sweep
    } else {
        NodeWalletClaimSpendKind::HtlcResolution
    };
    let spend = NodeWalletClaimSpend {
        kind,
        owner: facts.node,
        claims: with_fundings(facts, &inputs.claims),
        wallet_inputs: inputs.wallet,
        wallet_outputs,
        continuations: with_fundings(facts, &continuations),
    };
    let outcome =
        plan_node_wallet_claim_spend(facts.network, txid, timestamp(first)?, facts.asset, &spend)
            .map_err(CoreLnLifecycleError::Plan)?;
    Ok(Some(match outcome {
        NodeWalletClaimSpendOutcome::Planned { plan, .. } => CoreLnLifecycle::Planned {
            plan,
            claims: NodeWalletClaims {
                recognized: continuations,
                consumed: inputs.claims,
            },
        },
        NodeWalletClaimSpendOutcome::OutputsExceedInputs { .. } => {
            CoreLnLifecycle::NeedsReview(CoreLnReview::ClaimSpendUnbalanced)
        }
    }))
}

#[doc = r" Names the channel of each claim: the funding outpoint that the"]
#[doc = r" `channel_open` or `channel_close` movement of the claim's channel account names."]
fn with_fundings(facts: CoreLnLifecycleFacts<'_>, claims: &Outputs) -> Vec<NodeWalletClaim> {
    let account = |outpoint: OutPoint| {
        facts.chain_moves.iter().find_map(|record| {
            (matches!(record.account(), MovementAccount::Channel(_))
                && record.chain().is_some_and(|chain| chain.utxo() == outpoint))
            .then(|| record.account())
        })
    };
    let funding = |account: &MovementAccount| {
        facts.chain_moves.iter().find_map(|record| {
            (record.account() == account
                && matches!(record.primary_tag(), "channel_open" | "channel_close"))
            .then(|| {
                record
                    .chain()
                    .map(clams_source::movements::NativeChainMovement::utxo)
            })
            .flatten()
        })
    };
    claims
        .iter()
        .map(|(outpoint, sats)| NodeWalletClaim {
            outpoint: *outpoint,
            sats: *sats,
            funding: account(*outpoint).and_then(funding),
        })
        .collect()
}

fn spent_inputs<'a>(
    facts: CoreLnLifecycleFacts<'_>,
    txid: Txid,
    moves: &[&'a NativeMovementRecord],
) -> Inputs<'a> {
    let mut inputs = Inputs {
        claims: Vec::new(),
        wallet: Vec::new(),
        anchors: anchors(facts),
        first: None,
    };
    for record in moves
        .iter()
        .copied()
        .filter(|record| spent_by(record, txid))
    {
        let Some(chain) = record.chain() else {
            continue;
        };
        let consumed = match record.account() {
            MovementAccount::Channel(_) if record.debit_msat() > 0 => &mut inputs.claims,
            MovementAccount::Wallet if record.primary_tag() == "withdrawal" => &mut inputs.wallet,
            MovementAccount::Channel(_)
            | MovementAccount::Wallet
            | MovementAccount::External
            | MovementAccount::Unknown(_) => continue,
        };
        let Some(sats) = whole_sats(record.debit_msat()) else {
            continue;
        };
        consumed.push((chain.utxo(), sats));
        inputs.first = inputs.first.or(Some(record));
    }
    inputs.anchors.retain(|point| {
        facts
            .transaction
            .input
            .iter()
            .any(|input| input.previous_output == *point)
    });
    inputs
}

#[doc = r" How many consumed claims the node reports taking from a peer's revoked"]
#[doc = r" commitment: their creating channel credit carries the `penalty` tag."]
fn justice_claims(facts: CoreLnLifecycleFacts<'_>, claims: &Outputs) -> usize {
    claims
        .iter()
        .filter(|(point, _)| {
            facts.chain_moves.iter().any(|record| {
                record.primary_tag() == "penalty"
                    && record.credit_msat() > 0
                    && matches!(record.account(), MovementAccount::Channel(_))
                    && record.chain().is_some_and(|chain| chain.utxo() == *point)
            })
        })
        .count()
}

fn anchors(facts: CoreLnLifecycleFacts<'_>) -> Vec<OutPoint> {
    facts
        .chain_moves
        .iter()
        .filter(|record| record.primary_tag() == "anchor")
        .filter_map(NativeMovementRecord::chain)
        .filter(|chain| {
            matches!(
                chain.originating_account(),
                Some(MovementAccount::Channel(_))
            )
        })
        .map(clams_source::movements::NativeChainMovement::utxo)
        .collect()
}

fn unexplained_input(facts: CoreLnLifecycleFacts<'_>, inputs: &Inputs<'_>) -> Option<u32> {
    (0_u32..)
        .zip(&facts.transaction.input)
        .find(|(_, input)| {
            let point = input.previous_output;
            !inputs
                .claims
                .iter()
                .chain(&inputs.wallet)
                .any(|(owned, _)| *owned == point)
                && !inputs.anchors.contains(&point)
        })
        .map(|(index, _)| index)
}

fn created_outputs(
    facts: CoreLnLifecycleFacts<'_>,
    txid: Txid,
    moves: &[&NativeMovementRecord],
    anchor: bool,
) -> Reviewed<(Outputs, Outputs, bool)> {
    let mut unresolved = false;
    let mut wallet = Vec::new();
    let mut continuations = Vec::new();
    for (vout, output) in (0_u32..).zip(&facts.transaction.output) {
        let point = OutPoint::new(txid, vout);
        let Some(record) = moves.iter().copied().find(|record| {
            created_by(record, txid)
                && record.credit_msat() > 0
                && record.chain().is_some_and(|chain| chain.utxo() == point)
        }) else {
            if anchor {
                if facts.wallet_outputs.contains(&point) {
                    wallet.push((point, output.value.to_sat()));
                } else {
                    unresolved = true;
                }
                continue;
            }
            return Err(CoreLnReview::ClaimSpendOutputUnexplained { vout });
        };
        let Some(sats) = whole_sats(record.credit_msat()) else {
            return Err(CoreLnReview::ClaimSpendOutputUnexplained { vout });
        };
        match record.account() {
            MovementAccount::Wallet => wallet.push((point, sats)),
            MovementAccount::Channel(_) => continuations.push((point, sats)),
            MovementAccount::External | MovementAccount::Unknown(_) => {
                return Err(CoreLnReview::ClaimSpendOutputUnexplained { vout });
            }
        }
    }
    Ok((wallet, continuations, unresolved))
}
