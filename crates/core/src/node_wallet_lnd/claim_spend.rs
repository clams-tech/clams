#![doc = "Planning of LND claim spends from node records."]
use bitcoin::{OutPoint, Txid};
use clams_journal::channel::{
    NodeWalletClaim, NodeWalletClaimSpend, NodeWalletClaimSpendKind, NodeWalletClaimSpendOutcome,
    plan_node_wallet_claim_spend,
};

use super::resolution::{Disposition, disposition};
use super::review::{LndReview, LndSpendReview};
use super::types::{LndClaimSpendFacts, LndLifecycle, LndLifecycleError, LndResolution};
use crate::node_wallet_claims::NodeWalletClaims;

type Reviewed<T> = Result<T, LndReview>;
type Outputs = Vec<(OutPoint, u64)>;

#[doc = r" Inputs of one spend: consumed claims, of which `anchors` are anchor"]
#[doc = r" claims, outputs of a peer's revoked commitment and wallet outputs."]
#[derive(Default)]
struct Inputs<'a> {
    claims: Outputs,
    justice: Outputs,
    anchors: usize,
    wallet: Outputs,
    stages: Vec<(u32, &'a LndResolution)>,
}

#[doc = r" Outputs of one spend: wallet outputs and continuation claims."]
#[derive(Default)]
struct Created {
    wallet: Outputs,
    continuations: Outputs,
}

#[doc = r" Plans a wallet transaction that spends LND close resolutions or outputs of"]
#[doc = r" a peer's revoked commitment, or `None` when it spends neither a claim nor a"]
#[doc = r" revoked output. A swept anchor is a claim at its 330 satoshis, so an anchor"]
#[doc = r" CPFP spend's fee is its anchor and wallet inputs less its change. A spend of"]
#[doc = r" revoked outputs is a justice spend and may not also consume resolutions. A"]
#[doc = r" second-stage HTLC transaction turns each `FIRST_STAGE` input into the output"]
#[doc = r" paired with it."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a deterministic planning failure."]
pub fn prepare_lnd_claim_spend(
    facts: LndClaimSpendFacts<'_>,
) -> Result<Option<LndLifecycle>, LndLifecycleError> {
    let txid = facts.transaction.compute_txid();
    let inputs = match inputs(facts, txid) {
        Ok(inputs) => inputs,
        Err(review) => return Ok(Some(LndLifecycle::NeedsReview(review))),
    };
    if inputs.claims.is_empty() && inputs.justice.is_empty() {
        return Ok(None);
    }
    let only_anchors = inputs.justice.is_empty() && inputs.claims.len() == inputs.anchors;
    if only_anchors && inputs.wallet.is_empty() {
        return Ok(Some(LndLifecycle::NeedsReview(LndReview::Spend(
            LndSpendReview::AnchorUnfunded,
        ))));
    }
    let created = match outputs(facts, txid, &inputs.stages) {
        Ok(created) => created,
        Err(review) => return Ok(Some(LndLifecycle::NeedsReview(review))),
    };
    let (kind, consumed) = if !inputs.justice.is_empty() {
        (NodeWalletClaimSpendKind::Penalty, inputs.justice)
    } else if !created.continuations.is_empty() {
        (NodeWalletClaimSpendKind::HtlcResolution, inputs.claims)
    } else if only_anchors {
        (NodeWalletClaimSpendKind::Anchor, inputs.claims)
    } else {
        (NodeWalletClaimSpendKind::Sweep, inputs.claims)
    };
    let outcome = plan_node_wallet_claim_spend(
        facts.node.network,
        txid,
        facts.timestamp,
        facts.node.asset,
        &NodeWalletClaimSpend {
            kind,
            owner: facts.node.node,
            claims: with_fundings(facts, &consumed),
            wallet_inputs: inputs.wallet,
            wallet_outputs: created.wallet,
            continuations: with_fundings(facts, &created.continuations),
        },
    )
    .map_err(LndLifecycleError::Plan)?;
    Ok(Some(match outcome {
        NodeWalletClaimSpendOutcome::Planned { plan, .. } => LndLifecycle::Planned {
            plan,
            claims: NodeWalletClaims {
                recognized: created.continuations,
                consumed,
            },
        },
        NodeWalletClaimSpendOutcome::OutputsExceedInputs { .. } => {
            LndLifecycle::NeedsReview(LndReview::Spend(LndSpendReview::Unbalanced))
        }
    }))
}

fn inputs(facts: LndClaimSpendFacts<'_>, txid: Txid) -> Reviewed<Inputs<'_>> {
    let mut inputs = Inputs::default();
    for (vout, (index, input)) in (0_u32..).zip(facts.transaction.input.iter().enumerate()) {
        let point = input.previous_output;
        let unexplained = || LndReview::Spend(LndSpendReview::InputUnexplained { index });
        match resolution(facts, point).map(|found| (found, disposition(found))) {
            Some((found, kind @ (Disposition::Claim | Disposition::AnchorClaim))) => {
                if found.sweep_txid.is_some_and(|sweep| sweep != txid) {
                    return Err(LndReview::Spend(LndSpendReview::SweepConflict {
                        outpoint: point,
                    }));
                }
                inputs.claims.push((point, found.amount_sat));
                inputs.anchors = inputs
                    .anchors
                    .saturating_add(usize::from(kind == Disposition::AnchorClaim));
            }
            Some((found, Disposition::SecondStage)) => {
                if found.sweep_txid != Some(txid) {
                    return Err(LndReview::Spend(LndSpendReview::SweepConflict {
                        outpoint: point,
                    }));
                }
                inputs.claims.push((point, found.amount_sat));
                inputs.stages.push((vout, found));
            }
            Some((
                _,
                Disposition::Anchor
                | Disposition::Peer
                | Disposition::HtlcUnresolved
                | Disposition::CommitUnresolved
                | Disposition::Unsupported,
            )) => {
                return Err(unexplained());
            }
            None => match (
                facts.breach_outputs.get(&point),
                facts.wallet_inputs.get(&point),
            ) {
                (Some(sats), _) => inputs.justice.push((point, *sats)),
                (None, Some(sats)) => inputs.wallet.push((point, *sats)),
                (None, None) => return Err(unexplained()),
            },
        }
        if !inputs.justice.is_empty() && !inputs.claims.is_empty() {
            return Err(unexplained());
        }
    }
    Ok(inputs)
}

#[doc = r" Every output is a wallet output or the continuation paired with a"]
#[doc = r" second-stage input: same index, not the wallet's, carrying the HTLC's full"]
#[doc = r" value, and named by exactly one terminal report."]
fn outputs(
    facts: LndClaimSpendFacts<'_>,
    txid: Txid,
    stages: &[(u32, &LndResolution)],
) -> Reviewed<Created> {
    let mut created = Created::default();
    let unproven = |index: u32| LndReview::Spend(LndSpendReview::SecondStageUnproven { index });
    for (vout, output) in (0_u32..).zip(&facts.transaction.output) {
        let point = OutPoint::new(txid, vout);
        let sats = output.value.to_sat();
        let paired = stages.iter().find(|(index, _)| *index == vout);
        match (paired, facts.wallet_outputs.contains(&point)) {
            (Some(_), true) => return Err(unproven(vout)),
            (Some((_, stage)), false) => {
                if sats != stage.amount_sat {
                    return Err(unproven(vout));
                }
                if !terminal_report(facts, point, stage) {
                    return Err(LndReview::Spend(LndSpendReview::SecondStageUnpaired {
                        index: vout,
                    }));
                }
                created.continuations.push((point, sats));
            }
            (None, true) => created.wallet.push((point, sats)),
            (None, false) => {
                return Err(LndReview::Spend(LndSpendReview::OutputUnexplained { vout }));
            }
        }
    }
    match stages.iter().find(|(index, _)| {
        !created
            .continuations
            .iter()
            .any(|(point, _)| point.vout == *index)
    }) {
        Some((index, _)) => Err(unproven(*index)),
        None => Ok(created),
    }
}

#[doc = r" BOLT 3 second-level transactions pair each input with the output at the"]
#[doc = r" same index, and LND moves the HTLC's report to that output. Exactly one"]
#[doc = r" report must name it, of the same HTLC kind and value, with the terminal"]
#[doc = r" outcome BOLT 5 gives this side: `TIMEOUT` for an outgoing HTLC, `CLAIMED`"]
#[doc = r" for an incoming one."]
fn terminal_report(facts: LndClaimSpendFacts<'_>, point: OutPoint, stage: &LndResolution) -> bool {
    let mut reports = facts
        .channels
        .iter()
        .flat_map(|channel| &channel.resolutions)
        .filter(|later| later.outpoint == point);
    match (reports.next(), reports.next()) {
        (Some(later), None) => {
            later.kind == stage.kind
                && disposition(later) == Disposition::Claim
                && later.amount_sat == stage.amount_sat
        }
        (Some(_) | None, _) => false,
    }
}

#[doc = r" Names the channel of each claim: the closed channel whose close"]
#[doc = r" transaction created it or whose resolutions report it."]
fn with_fundings(facts: LndClaimSpendFacts<'_>, claims: &Outputs) -> Vec<NodeWalletClaim> {
    claims
        .iter()
        .map(|(outpoint, sats)| NodeWalletClaim {
            outpoint: *outpoint,
            sats: *sats,
            funding: facts
                .channels
                .iter()
                .find(|channel| {
                    channel.closing_txid == outpoint.txid
                        || channel
                            .resolutions
                            .iter()
                            .any(|resolution| resolution.outpoint == *outpoint)
                })
                .map(|channel| channel.funding),
        })
        .collect()
}

fn resolution(facts: LndClaimSpendFacts<'_>, point: OutPoint) -> Option<&LndResolution> {
    facts
        .channels
        .iter()
        .flat_map(|channel| &channel.resolutions)
        .find(|resolution| resolution.outpoint == point)
}
