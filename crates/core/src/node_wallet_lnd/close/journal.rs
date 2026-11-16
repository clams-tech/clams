#![doc = "The journal of one planned LND close."]
use bitcoin::Txid;
use clams_journal::channel::{ChannelId, NodeWalletClose, plan_node_wallet_close};

use super::super::types::{LndCloseFacts, LndLifecycle, LndLifecycleError};
use super::{Outputs, Release};
use crate::node_wallet_claims::NodeWalletClaims;

pub(super) fn journal(
    facts: LndCloseFacts<'_>,
    txid: Txid,
    release: Release,
    wallet_outputs: Outputs,
) -> Result<LndLifecycle, LndLifecycleError> {
    let Release {
        balance_msats,
        claims,
        peer_funded,
    } = release;
    let node = facts.node;
    let channel = ChannelId::new(&format!("lnd:{}:{}", node.network, facts.channel.funding))
        .map_err(|error| LndLifecycleError::Plan(error.to_string()))?;
    let outcome = plan_node_wallet_close(
        node.network,
        txid,
        facts.timestamp,
        node.asset,
        &NodeWalletClose {
            channel,
            funding: facts.channel.funding,
            owner: node.node,
            close_msats: balance_msats,
            wallet_outputs,
            claims: claims.clone(),
            peer_funded_claims: peer_funded.clone(),
        },
    )
    .map_err(LndLifecycleError::Plan)?;
    Ok(LndLifecycle::Planned {
        plan: outcome.plan,
        claims: NodeWalletClaims {
            recognized: claims.into_iter().chain(peer_funded).collect(),
            consumed: Vec::new(),
        },
    })
}
