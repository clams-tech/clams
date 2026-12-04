#![doc = "LND node, resolution and closed channel fact types."]
use std::collections::{BTreeMap, BTreeSet};

use bitcoin::{Network, OutPoint, Transaction, Txid};
use clams_journal::JournalPlan;
use clams_ledger::{AssetId, ConnectionId, Timestamp};
use clams_source::closing::{ClosingInitiator, NativeCloseType};
use clams_source::routing::{NativeResolutionOutcome, NativeResolutionType};

use super::review::LndReview;
use crate::node_wallet_claims::NodeWalletClaims;

#[doc = r" The owned LND node, its network and the journal asset."]
#[derive(Debug, Clone, Copy)]
pub struct LndNode {
    #[doc = r" Configured network."]
    pub network: Network,
    #[doc = r" Owned LND connection: node wallet and channel owner."]
    pub node: ConnectionId,
    #[doc = r" Bitcoin asset for the planned journal."]
    pub asset: AssetId,
}

#[doc = r" One output LND reports resolving after a close."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LndResolution {
    #[doc = r" What the output pays."]
    pub kind: NativeResolutionType,
    #[doc = r" How LND reports the output ended."]
    pub outcome: NativeResolutionOutcome,
    #[doc = r" Resolved output."]
    pub outpoint: OutPoint,
    #[doc = r" Reported output value."]
    pub amount_sat: u64,
    #[doc = r" Transaction LND reports sweeping the output, if any."]
    pub sweep_txid: Option<Txid>,
}

#[doc = r" One retained `closedchannels` row with its close balances and resolutions."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LndClosedChannel {
    #[doc = r" Funding outpoint."]
    pub funding: OutPoint,
    #[doc = r" Transaction that closed the channel."]
    pub closing_txid: Txid,
    #[doc = r" Reported close type."]
    pub close_type: NativeCloseType,
    #[doc = r" Reported channel opener."]
    pub opener: ClosingInitiator,
    #[doc = r" Channel capacity."]
    pub capacity_sat: u64,
    #[doc = r" Balance LND reports settled to this side by the close."]
    pub settled_sat: u64,
    #[doc = r" Outputs LND reports resolving after the close."]
    pub resolutions: Vec<LndResolution>,
}

#[doc = r" Facts for the transaction that closed one LND channel."]
#[derive(Debug, Clone, Copy)]
pub struct LndCloseFacts<'a> {
    #[doc = r" Owned node."]
    pub node: LndNode,
    #[doc = r" Consensus closing transaction."]
    pub transaction: &'a Transaction,
    #[doc = r" Block time of the closing transaction."]
    pub timestamp: Timestamp,
    #[doc = r" Outputs of the closing transaction the node wallet owns."]
    pub wallet_outputs: &'a BTreeSet<OutPoint>,
    #[doc = r" Outputs of the closing transaction that retained node wallet"]
    #[doc = r" transactions spend: the proof that this side swept an `UNCLAIMED`"]
    #[doc = r" commitment output, and the outputs a breach close's justice spends take."]
    pub wallet_spent: &'a BTreeSet<OutPoint>,
    #[doc = r" Closed channel naming this transaction."]
    pub channel: &'a LndClosedChannel,
    #[doc = r" The channel's archived history, or `None` when its row names no short channel id."]
    pub history: Option<LndChannelHistory>,
}

#[doc = r" One closed channel's opening push and the archived totals that crossed it: the facts its"]
#[doc = r" running balance sums."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LndChannelHistory {
    #[doc = r" Opening push in satoshis; LND reports none for a channel the archive never saw open,"]
    #[doc = r" and the opening books that as zero."]
    pub push_sat: Option<u64>,
    #[doc = r" Settled invoice HTLCs that arrived on the channel, in millisatoshis."]
    pub received_msat: u64,
    #[doc = r" Succeeded payment attempts that left through the channel, fees included, in millisatoshis."]
    pub paid_msat: u64,
    #[doc = r" Settled forwards that arrived on the channel, in millisatoshis."]
    pub forwarded_in_msat: u64,
    #[doc = r" Settled forwards that left through the channel, in millisatoshis."]
    pub forwarded_out_msat: u64,
}

#[doc = r" Facts for one wallet transaction that may spend LND close outputs."]
#[derive(Debug, Clone, Copy)]
pub struct LndClaimSpendFacts<'a> {
    #[doc = r" Owned node."]
    pub node: LndNode,
    #[doc = r" Consensus spending transaction."]
    pub transaction: &'a Transaction,
    #[doc = r" Effective time of the spending transaction."]
    pub timestamp: Timestamp,
    #[doc = r" Closed channels whose resolutions this transaction may spend."]
    pub channels: &'a [LndClosedChannel],
    #[doc = r" Wallet-owned previous outputs and their exact values."]
    pub wallet_inputs: &'a BTreeMap<OutPoint, u64>,
    #[doc = r" Consensus outputs of hydrated breach closing transactions, by value."]
    pub breach_outputs: &'a BTreeMap<OutPoint, u64>,
    #[doc = r" Outputs of this transaction the node wallet owns."]
    pub wallet_outputs: &'a BTreeSet<OutPoint>,
}

#[doc = r" Decision for one LND close or claim spend."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LndLifecycle {
    #[doc = r" The close left this side nothing; nothing is journaled."]
    NotNodeActivity,
    #[doc = r" A planned close or claim spend."]
    Planned {
        #[doc = r" Unmapped journal plan."]
        plan: JournalPlan,
        #[doc = r" Claims the journal recognizes and consumes once it is accepted."]
        claims: NodeWalletClaims,
    },
    #[doc = r" Facts remain unresolved."]
    NeedsReview(LndReview),
}

#[doc = r" Invalid facts or deterministic planning failure."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LndLifecycleError {
    #[doc = r" Exact monetary arithmetic overflowed."]
    #[error("node-wallet amount overflow")]
    AmountOverflow,
    #[doc = r" Journal planning failed."]
    #[error("node-wallet journal planning failed: {0}")]
    Plan(String),
}
