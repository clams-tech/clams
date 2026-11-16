#![doc = "Preparation of a node-wallet received push."]
use bitcoin::Network;
use clams_journal::channel::{NodeWalletReceivedPush, plan_node_wallet_received_push};
use clams_ledger::{AssetId, ConnectionId, DateTime, Utc};
use clams_source::{
    SourceProtocol,
    funding::{FundingOpener, NativeFundingRecord},
};

use super::{
    record::{identity, resolve_push, single_funder_contributions},
    types::{
        NodeWalletFundingDisposition as Disposition, NodeWalletFundingError,
        NodeWalletFundingIdentity as Identity, NodeWalletFundingReviewReason as Review,
        NodeWalletPushReview as PushReview,
    },
};

#[doc = r" Inputs bound to one channel a peer opened with a push to this node."]
#[doc = r""]
#[doc = r" The peer's funding transaction is not node wallet history and its inputs"]
#[doc = r" are never ours, so it is not an input: the node record supplies the"]
#[doc = r" opener, capacity and push, and the caller supplies when the push posts."]
#[derive(Debug, Clone, Copy)]
pub struct NodeWalletReceivedPushInput<'a> {
    #[doc = r" Profile-selected Bitcoin network."]
    pub network: Network,
    #[doc = r" Node connection whose channel record is being replayed."]
    pub node_connection: ConnectionId,
    #[doc = r" Decoded retained native channel record."]
    pub native_record: &'a NativeFundingRecord,
    #[doc = r" When the push posts: the node's channel-open movement time or the"]
    #[doc = r" funding transaction's confirmation time."]
    pub received_at: DateTime<Utc>,
    #[doc = r" The node's channel-open credit in millisatoshis. A forgotten Core"]
    #[doc = r" Lightning channel's closed record omits its contributions, so the open"]
    #[doc = r" movement, which must credit the peer-funded zero local share, stands in."]
    pub open_movement_msats: Option<u64>,
}

#[doc = r" One prepared push received through a peer-opened channel."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeWalletReceivedPushResult {
    #[doc = r" Stable opening identity."]
    pub identity: Identity,
    #[doc = r" Planned push journal or typed review."]
    pub disposition: Disposition,
}

#[doc = r" Prepares the push a peer made to this node when opening a channel."]
#[doc = r""]
#[doc = r" BOLT 2 `push_msat` is the acceptor's opening balance, so the node record's"]
#[doc = r" opener, capacity and push are the whole evidence. The peer must be the sole"]
#[doc = r" funder of the exact capacity. The push posts at `received_at`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns an error for exact arithmetic overflow, invalid lifecycle facts or"]
#[doc = r" deterministic journal identity failure. Unsupported evidence is a typed"]
#[doc = r" review disposition."]
pub fn prepare_node_wallet_received_push(
    input: NodeWalletReceivedPushInput<'_>,
    asset: AssetId,
) -> Result<NodeWalletReceivedPushResult, NodeWalletFundingError> {
    let identity = identity(input.network, input.native_record)?;
    let validated = validate(&input);
    let disposition = match validated {
        Ok(push_msats) => Disposition::Planned(vec![plan_node_wallet_received_push(
            &NodeWalletReceivedPush {
                network: input.network,
                funding_outpoint: identity.funding_outpoint,
                channel_id: identity.channel_id.clone(),
                lightning_wallet: input.node_connection,
                amount_msats: push_msats,
                timestamp: input.received_at,
            },
            asset,
        )?]),
        Err(reason) => Disposition::NeedsReview(reason),
    };
    Ok(NodeWalletReceivedPushResult {
        identity,
        disposition,
    })
}

fn validate(input: &NodeWalletReceivedPushInput<'_>) -> Result<u64, Review> {
    let record = input.native_record;
    if !matches!(record.protocol(), SourceProtocol::Lnd | SourceProtocol::Cln) {
        return Err(Review::UnsupportedProtocol);
    }
    match record.opener() {
        Some(FundingOpener::Remote) => {}
        Some(FundingOpener::Local) => return Err(Review::OpenerMismatch),
        None => return Err(Review::InitiatorUnavailable),
    }
    let capacity_sats = record.capacity_sat().ok_or(Review::CapacityUnavailable)?;
    if record.protocol() == SourceProtocol::Cln {
        single_funder_contributions(
            record,
            FundingOpener::Remote,
            capacity_sats,
            input.open_movement_msats,
        )?;
    }
    let push_msats = resolve_push(record)?;
    if capacity_sats
        .checked_mul(1_000)
        .is_none_or(|capacity_msats| push_msats > capacity_msats)
    {
        return Err(Review::Push(PushReview::PushExceedsCapacity {
            amount_msats: push_msats,
        }));
    }
    Ok(push_msats)
}
