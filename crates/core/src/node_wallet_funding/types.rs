#![doc = "Input, identity and result types of node-wallet funding."]
use bitcoin::{BlockHash, Network, OutPoint, Txid};
use clams_journal::{
    JournalPlan,
    channel::{ChannelId, ChannelPlanOutcome, ChannelReviewReason, ChannelSkipReason},
};
use clams_ledger::{ConnectionId, Timestamp};

#[doc = r" A channel peer's explicit accounting-scope classification."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeWalletPeer {
    #[doc = r" The peer is outside the complete accounting scope."]
    External,
    #[doc = r" The peer is represented by another owned Lightning and on-chain wallet."]
    Owned {
        #[doc = r" Peer Lightning connection."]
        lightning_wallet: ConnectionId,
        #[doc = r" Peer on-chain wallet connection."]
        onchain_wallet: ConnectionId,
    },
}

#[doc = r" Positive transaction inclusion facts reported by one Lightning node."]
#[doc = r""]
#[doc = r" This remains separate from the generic Bitcoin Confirmation type and"]
#[doc = r" archive. `transaction_timestamp` is the node's transaction or movement"]
#[doc = r" timestamp, not a block timestamp."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeReportedConfirmation {
    #[doc = r" Node connection that supplied the retained transaction row."]
    pub source_connection: ConnectionId,
    #[doc = r" Positive confirmation count reported or derived from the node's tip."]
    pub confirmation_count: u32,
    #[doc = r" Positive active-chain height reported by the node."]
    pub block_height: u32,
    #[doc = r" Block hash when the node's API reports one; Core Lightning does not."]
    pub block_hash: Option<BlockHash>,
    #[doc = r" Transaction timestamp reported by the node."]
    pub transaction_timestamp: Timestamp,
}

#[doc = r" Inputs bound to one retained LND channel and funding transaction."]
#[doc = r""]
#[doc = r" The caller binds `native_record_connection` to the source observation which"]
#[doc = r" produced `native_record`. `transaction` must be exact, unconfirmed Bitcoin"]
#[doc = r" evidence with known parent values and complete ownership scope;"]
#[doc = r" node-reported inclusion is supplied separately in `confirmation`."]
#[derive(Debug)]
pub struct NodeWalletFundingInput<'a> {
    #[doc = r" Profile-selected Bitcoin network."]
    pub network: Network,
    #[doc = r" LND connection whose channel and transaction history are being replayed."]
    pub node_connection: ConnectionId,
    #[doc = r" Decoded retained native channel record."]
    pub native_record: &'a clams_source::funding::NativeFundingRecord,
    #[doc = r" Local on-chain wallet for the funder's funding principal and fee."]
    pub local_onchain_wallet: ConnectionId,
    #[doc = r" Explicit peer scope."]
    pub peer: NodeWalletPeer,
    #[doc = r" Exact reconciled transaction and parent/ownership facts, without a"]
    #[doc = r" synthetic active-chain confirmation."]
    pub transaction: clams_journal::bitcoin::ResolvedBitcoinTransaction,
    #[doc = r" Separate node-reported inclusion facts."]
    pub confirmation: NodeReportedConfirmation,
    #[doc = r" Local balance the node's own channel-open movement recorded, in"]
    #[doc = r" millisatoshis. It stands in for the Core Lightning contributions a"]
    #[doc = r" closed-channel record omits, and must equal the single funder's share."]
    pub open_movement_msats: Option<u64>,
}

#[doc = r" Stable identity of one node-wallet channel opening."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeWalletFundingIdentity {
    #[doc = r" Bitcoin network established by the selected profile."]
    pub network: Network,
    #[doc = r" Exact funding transaction identifier."]
    pub txid: Txid,
    #[doc = r" Exact funding output."]
    pub funding_outpoint: OutPoint,
    #[doc = r" Journal channel identity derived from network and outpoint."]
    pub channel_id: ChannelId,
}

#[doc = r" Why a node-wallet opening remains in review."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeWalletFundingReviewReason {
    #[doc = r" Native row is neither an LND nor a Core Lightning funding record."]
    UnsupportedProtocol,
    #[doc = r" A generic Bitcoin confirmation was attached to node-wallet facts."]
    GenericConfirmationPresent,
    #[doc = r" Node confirmation count, height, block hash, or timestamp is not positive."]
    InvalidNodeConfirmation,
    #[doc = r" The transaction has no output at the native funding outpoint."]
    FundingOutputMissing,
    #[doc = r" The channel's explicit local/remote initiator field is absent."]
    InitiatorUnavailable,
    #[doc = r" The node's channel record reports no capacity."]
    CapacityUnavailable,
    #[doc = r" The reported opener is not the side this opening path requires."]
    OpenerMismatch,
    #[doc = r" Core Lightning contributions are absent or are not one sole funder's"]
    #[doc = r" complete capacity matching the reported initiator."]
    ContributionsUnsupported {
        #[doc = r" Reported local contribution, when present."]
        local_sats: Option<u64>,
        #[doc = r" Reported remote contribution, when present."]
        remote_sats: Option<u64>,
    },
    #[doc = r" Native push evidence is outside the supported push path."]
    Push(NodeWalletPushReview),
    #[doc = r" Transaction roles, ownership, or values are outside the one-channel opening path."]
    Transaction(NodeWalletTransactionReview),
    #[doc = r" Required local or owned-peer wallet is outside transaction evidence scope."]
    WalletOutsideEvidenceScope {
        #[doc = r" Wallet connection absent from the evidence scope."]
        connection: ConnectionId,
    },
    #[doc = r" Existing journal channel validation returned a review outcome."]
    Channel(ChannelReviewReason),
}

#[doc = r" Why native push evidence keeps a node-wallet opening in review."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeWalletPushReview {
    #[doc = r" The reported push exceeds the funder's channel capacity."]
    PushExceedsCapacity {
        #[doc = r" The resolved push in millisatoshis."]
        amount_msats: u64,
    },
}

#[doc = r" Why the opening transaction keeps a node-wallet opening in review."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeWalletTransactionReview {
    #[doc = r" A transaction input or output has a specialized role outside this"]
    #[doc = r" one-channel opening path."]
    UnsupportedTransactionRole {
        #[doc = r" Input outpoint or output index identifying the unsupported role."]
        location: String,
    },
    #[doc = r" Exact ownership does not identify one funder for the complete transaction."]
    UnsupportedFunderOwnership,
    #[doc = r" A transaction input value needed to compute the actual miner fee is absent."]
    MissingInputAmount {
        #[doc = r" Previous output whose exact value is unavailable."]
        previous_output: OutPoint,
    },
    #[doc = r" Transaction inputs do not cover all exact transaction outputs."]
    TransactionValueMismatch,
    #[doc = r" This wallet's inputs do not cover its change, its contribution and a"]
    #[doc = r" share of the fee no larger than the transaction's fee."]
    DualFundedFeeShareInvalid,
}

impl NodeWalletFundingReviewReason {
    #[doc = r" Returns the stable issue code for retained review diagnostics."]
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::UnsupportedProtocol => "unsupported_protocol",
            Self::GenericConfirmationPresent => "generic_confirmation_present",
            Self::InvalidNodeConfirmation => "invalid_node_confirmation",
            Self::FundingOutputMissing => "funding_output_missing",
            Self::InitiatorUnavailable => "initiator_unavailable",
            Self::CapacityUnavailable => "capacity_unavailable",
            Self::OpenerMismatch => "opener_mismatch",
            Self::ContributionsUnsupported { .. } => "contributions_unsupported",
            Self::Push(reason) => reason.code(),
            Self::Transaction(reason) => reason.code(),
            Self::WalletOutsideEvidenceScope { .. } => "wallet_outside_evidence_scope",
            Self::Channel(_) => "channel_plan_review",
        }
    }
}

impl NodeWalletPushReview {
    #[doc = r" Returns the stable issue code for retained review diagnostics."]
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::PushExceedsCapacity { .. } => "push_exceeds_capacity",
        }
    }
}

impl NodeWalletTransactionReview {
    #[doc = r" Returns the stable issue code for retained review diagnostics."]
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::UnsupportedTransactionRole { .. } => "unsupported_transaction_role",
            Self::UnsupportedFunderOwnership => "unsupported_funder_ownership",
            Self::MissingInputAmount { .. } => "missing_input_amount",
            Self::TransactionValueMismatch => "transaction_value_mismatch",
            Self::DualFundedFeeShareInvalid => "dual_funded_fee_share_invalid",
        }
    }
}

#[doc = r" Outcome of preparing one node-wallet opening."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeWalletFundingDisposition {
    #[doc = r" Account-independent journal plans for the local funding principal and fee."]
    Planned(Vec<JournalPlan>),
    #[doc = r" No value in the supplied accounting scope needs a journal."]
    Skipped(ChannelSkipReason),
    #[doc = r" Evidence is incomplete or outside the supported node-wallet subset."]
    NeedsReview(NodeWalletFundingReviewReason),
}

impl From<ChannelPlanOutcome> for NodeWalletFundingDisposition {
    fn from(outcome: ChannelPlanOutcome) -> Self {
        match outcome {
            ChannelPlanOutcome::Planned(plans) => Self::Planned(plans),
            ChannelPlanOutcome::Skipped(reason) => Self::Skipped(reason),
            ChannelPlanOutcome::NeedsReview(reason) => {
                Self::NeedsReview(NodeWalletFundingReviewReason::Channel(reason))
            }
        }
    }
}

#[doc = r" Auditable result of one node-wallet channel-opening preparation."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeWalletFundingResult {
    #[doc = r" Stable network, transaction, outpoint, and native evidence identity."]
    pub identity: NodeWalletFundingIdentity,
    #[doc = r" Positive LND node-reported inclusion authority used for journal time."]
    pub confirmation: NodeReportedConfirmation,
    #[doc = r" Planned journals, review reason, or an intentional no-owned-value result."]
    pub disposition: NodeWalletFundingDisposition,
}

#[doc = r" Failure while preparing node-wallet funding facts or exact journals."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum NodeWalletFundingError {
    #[doc = r" Exact channel lifecycle fact construction failed."]
    #[error(transparent)]
    Facts(#[from] clams_journal::channel::LifecycleFactsError),
    #[doc = r" Exact journal planning failed."]
    #[error(transparent)]
    Planning(#[from] clams_journal::channel::ChannelPlanError),
    #[doc = r" Funding amount conversion overflowed."]
    #[error("amount overflow while converting funding sats to millisatoshis")]
    AmountOverflow,
    #[doc = r" A stable channel identity was invalid."]
    #[error(transparent)]
    ChannelId(#[from] clams_journal::channel::ChannelIdError),
    #[doc = r" Node-reported transaction time was not positive."]
    #[error(transparent)]
    NodeTime(#[from] clams_journal::channel::NodeWalletFundingTimeError),
}
