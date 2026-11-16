#![doc = "Planning of LND breach closes from node records."]
use bitcoin::{OutPoint, Txid};
use clams_journal::channel::{
    ChannelId, NodeWalletBreach, NodeWalletClose, plan_node_wallet_breach_close,
};
use clams_source::closing::ClosingInitiator;

use super::close::{ANCHOR_SATS, closes_channel};
use super::review::{LndBreachReview, LndResolutionReview, LndReview};
use super::types::{LndCloseFacts, LndLifecycle, LndLifecycleError};
use crate::node_wallet_claims::NodeWalletClaims;

type Reviewed<T> = Result<T, LndReview>;
type Outputs = Vec<(OutPoint, u64)>;

#[doc = r" Outputs of a peer's revoked commitment, as the node's records attribute them."]
#[derive(Default)]
struct Revoked {
    wallet: Outputs,
    claims: Outputs,
    anchors: Vec<OutPoint>,
}

#[doc = r" Plans a close LND reports as the peer's breach. Only LND's breach arbiter"]
#[doc = r" reports `BREACH_CLOSE`, so the peer published the revoked commitment. The"]
#[doc = r" settled balance is this side's balance in the peer's latest commitment;"]
#[doc = r" outputs the wallet owns are delivered, outputs retained wallet transactions"]
#[doc = r" spend are claims those justice spends take, and every other output must"]
#[doc = r" carry the anchor value. LND reports no resolutions for a breach, and a"]
#[doc = r" commitment with more than the two balance outputs carries HTLCs."]
pub(super) fn plan(
    facts: LndCloseFacts<'_>,
    txid: Txid,
) -> Result<Reviewed<LndLifecycle>, LndLifecycleError> {
    let channel = facts.channel;
    if channel.opener != ClosingInitiator::Remote {
        return Ok(Err(LndReview::Breach(LndBreachReview::OpenerUnsupported)));
    }
    if !closes_channel(facts, txid) {
        return Ok(Err(LndReview::CloseChannelUnknown));
    }
    if let Some(resolution) = channel.resolutions.first() {
        return Ok(Err(LndReview::Resolution(
            LndResolutionReview::Unsupported {
                outpoint: resolution.outpoint,
            },
        )));
    }
    let revoked = match attribute(facts, txid) {
        Ok(revoked) => revoked,
        Err(review) => return Ok(Err(review)),
    };
    if channel.settled_sat == 0 {
        return Ok(Err(LndReview::Breach(
            LndBreachReview::SettledBalanceUnreported,
        )));
    }
    journal(facts, txid, revoked).map(Ok)
}

fn attribute(facts: LndCloseFacts<'_>, txid: Txid) -> Reviewed<Revoked> {
    let mut revoked = Revoked::default();
    for (vout, output) in (0_u32..).zip(&facts.transaction.output) {
        let point = OutPoint::new(txid, vout);
        let sats = output.value.to_sat();
        if facts.wallet_outputs.contains(&point) {
            revoked.wallet.push((point, sats));
        } else if facts.wallet_spent.contains(&point) {
            revoked.claims.push((point, sats));
        } else if sats == ANCHOR_SATS && revoked.anchors.len() < 2 {
            revoked.anchors.push(point);
        } else {
            return Err(LndReview::Breach(LndBreachReview::OutputUnswept { vout }));
        }
    }
    if revoked.wallet.len().saturating_add(revoked.claims.len()) > 2 {
        return Err(LndReview::Breach(LndBreachReview::HtlcUnsupported));
    }
    Ok(revoked)
}

fn journal(
    facts: LndCloseFacts<'_>,
    txid: Txid,
    revoked: Revoked,
) -> Result<LndLifecycle, LndLifecycleError> {
    let node = facts.node;
    let channel = ChannelId::new(&format!("lnd:{}:{}", node.network, facts.channel.funding))
        .map_err(|error| LndLifecycleError::Plan(error.to_string()))?;
    let close_msats = facts
        .channel
        .settled_sat
        .checked_mul(1000)
        .ok_or(LndLifecycleError::AmountOverflow)?;
    let outcome = plan_node_wallet_breach_close(
        node.network,
        txid,
        facts.timestamp,
        node.asset,
        &NodeWalletClose {
            channel,
            funding: facts.channel.funding,
            owner: node.node,
            close_msats,
            wallet_outputs: revoked.wallet,
            claims: revoked.claims.clone(),
            peer_funded_claims: Vec::new(),
        },
        &NodeWalletBreach::PeerRevoked,
    )
    .map_err(LndLifecycleError::Plan)?;
    Ok(LndLifecycle::Planned {
        plan: outcome.plan,
        claims: NodeWalletClaims {
            recognized: revoked.claims,
            consumed: Vec::new(),
        },
    })
}
