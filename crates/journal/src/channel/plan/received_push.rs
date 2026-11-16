#![doc = r" The push a peer made to this node when it opened a channel, planned from the node's own facts."]

use clams_ledger::{AssetId, ConnectionId, DateTime, Utc};

use super::{
    ChannelId, ChannelPlanError, JournalPlan, PartySide, PushTreatment, plan, push_journal,
    push_line_stem, received_push_postings,
};
use crate::bitcoin::{Network, OutPoint};

#[doc = r" One push a peer made to the node's Lightning balance when it opened a channel."]
#[doc = r""]
#[doc = r" The peer's funding transaction is not an input: its inputs are never owned"]
#[doc = r" and cannot be known, so only the funding output and the push time are"]
#[doc = r" needed."]
#[derive(Debug, Clone)]
pub struct NodeWalletReceivedPush {
    #[doc = r" Network of the funding transaction."]
    pub network: Network,
    #[doc = r" Funding output of the peer's transaction that opened the channel."]
    pub funding_outpoint: OutPoint,
    #[doc = r" Stable channel identity."]
    pub channel_id: ChannelId,
    #[doc = r" Lightning wallet of the receiving node."]
    pub lightning_wallet: ConnectionId,
    #[doc = r" Exact pushed balance in millisatoshis."]
    pub amount_msats: u64,
    #[doc = r" When the push posts."]
    pub timestamp: DateTime<Utc>,
}

#[doc = r" Plans the `channel.push` journal that credits the received-push role and"]
#[doc = r" opens the node's Lightning balance. Its identity matches the push journal"]
#[doc = r" of [`super::plan_node_wallet_channel_funding`] for the same channel."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`ChannelPlanError`] for a zero amount or an invalid identity."]
pub fn plan_node_wallet_received_push(
    push: &NodeWalletReceivedPush,
    asset: AssetId,
) -> Result<JournalPlan, ChannelPlanError> {
    let stem = push_line_stem(
        &push.channel_id,
        PartySide::B,
        PartySide::A,
        PushTreatment::Counterparty,
    );
    plan(
        push_journal(push.network, push.funding_outpoint.txid, &push.channel_id),
        push.timestamp,
        crate::ChannelActivityKind::Push,
        received_push_postings(
            &stem,
            crate::instruments::channel(push.lightning_wallet, push.funding_outpoint),
            asset,
            push.amount_msats,
        )?
        .into(),
    )
}
