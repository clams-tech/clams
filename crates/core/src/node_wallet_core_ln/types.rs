#![doc = "Core Lightning lifecycle facts and review types."]
use std::collections::BTreeSet;

use bitcoin::{Network, OutPoint, Transaction};
use clams_journal::JournalPlan;

use crate::node_wallet_claims::NodeWalletClaims;
use clams_ledger::{AssetId, ConnectionId};
use clams_source::movements::NativeMovementRecord;

#[doc = r" Retained node facts bounding one Core Lightning transaction decision."]
#[derive(Debug, Clone, Copy)]
pub struct CoreLnLifecycleFacts<'a> {
    #[doc = r" Configured network."]
    pub network: Network,
    #[doc = r" Owned Core Lightning connection: node wallet and channel owner."]
    pub node: ConnectionId,
    #[doc = r" Bitcoin asset for the planned journal."]
    pub asset: AssetId,
    #[doc = r" Consensus transaction from the node's `listtransactions` snapshot."]
    pub transaction: &'a Transaction,
    #[doc = r" Reported height; absent or zero means unconfirmed."]
    pub block_height: Option<u32>,
    #[doc = r" Tip height the node reported in the run's `getinfo`."]
    pub tip_height: Option<u32>,
    #[doc = r" Every outpoint in the retained `listfunds(spent=true)` snapshot."]
    pub wallet_outputs: &'a BTreeSet<OutPoint>,
    #[doc = "The delayed output CLN identified for a return to its wallet before the movement is recorded."]
    pub delayed_return: Option<OutPoint>,
    #[doc = r" Every retained `listchainmoves` row of the run."]
    pub chain_moves: &'a [NativeMovementRecord],
    #[doc = r" Funding outpoints named by the node's peer and closed channel records."]
    pub channel_fundings: &'a BTreeSet<OutPoint>,
}

#[doc = r" Why a Core Lightning transaction stays in review."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreLnReview {
    #[doc = r" No tip was reported, or the reported height is above it."]
    InclusionUnavailable,
    #[doc = r" More than one `channel_close` row names this transaction."]
    MultipleCloseMovements,
    #[doc = r" The closed funding outpoint has no retained channel record."]
    CloseChannelUnknown {
        #[doc = r" Funding outpoint named by the close movement."]
        funding: OutPoint,
    },
    #[doc = r" A transaction input is neither a claim, a wallet output nor an anchor."]
    ClaimSpendInputUnexplained {
        #[doc = r" Input index."]
        index: u32,
    },
    #[doc = r" A claim-spend output is neither a wallet deposit nor a continuation claim."]
    ClaimSpendOutputUnexplained {
        #[doc = r" Output index."]
        vout: u32,
    },
    #[doc = r" Owned claim-spend outputs exceed its owned inputs."]
    ClaimSpendUnbalanced,
    #[doc = r" The penalty movements report stolen or burned value, mix both breach"]
    #[doc = r" directions, or appear without a close or justice spend they explain."]
    PenaltyUnsupported,
    #[doc = r" An output of a revoked commitment has no movement the breach explains."]
    BreachOutputUnresolved {
        #[doc = r" Output index."]
        vout: u32,
    },
    #[doc = r" A close or receipt also spends wallet outputs."]
    WalletInputsUnsupported,
    #[doc = r" The node tagged an output of the close `ignored`, so it reports no owner"]
    #[doc = r" for that value."]
    OutputIgnored {
        #[doc = r" Output index."]
        vout: u32,
    },
    #[doc = r" The close movement names no output, so its channel cannot be identified."]
    CloseUnidentified,
}

impl CoreLnReview {
    #[doc = r" Stable issue code."]
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InclusionUnavailable => "node_inclusion_unavailable",
            Self::MultipleCloseMovements => "multiple_close_movements",
            Self::CloseChannelUnknown { .. } => "close_channel_unknown",
            Self::ClaimSpendInputUnexplained { .. } => "claim_spend_input_unexplained",
            Self::ClaimSpendOutputUnexplained { .. } => "claim_spend_output_unexplained",
            Self::ClaimSpendUnbalanced => "claim_spend_unbalanced",
            Self::PenaltyUnsupported => "penalty_unsupported",
            Self::BreachOutputUnresolved { .. } => "breach_output_unresolved",
            Self::WalletInputsUnsupported => "wallet_inputs_unsupported",
            Self::OutputIgnored { .. } => "output_ignored",
            Self::CloseUnidentified => "close_unidentified",
        }
    }
}

#[doc = r" Decision for one Core Lightning transaction."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreLnLifecycle {
    #[doc = r" The node reports the transaction unconfirmed; nothing is journaled."]
    Pending,
    #[doc = r" The transaction touches neither the node wallet nor its channels."]
    NotNodeActivity,
    #[doc = r" Another planner owns this transaction (an opening or a wallet spend)."]
    NotApplicable,
    #[doc = r" A planned receipt, close or claim spend."]
    Planned {
        #[doc = r" Unmapped journal plan."]
        plan: JournalPlan,
        #[doc = r" Claims the journal recognizes and consumes once it is accepted."]
        claims: NodeWalletClaims,
    },
    #[doc = r" Facts remain unresolved."]
    NeedsReview(CoreLnReview),
}

#[doc = r" Invalid facts or deterministic planning failure."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CoreLnLifecycleError {
    #[doc = r" A movement timestamp is not a positive representable time."]
    #[error("node movement timestamp is invalid")]
    Timestamp,
    #[doc = r" A movement timestamp exceeds the signed time range."]
    #[error("node movement timestamp is out of range")]
    TimestampRange(#[from] std::num::TryFromIntError),
    #[doc = r" Exact monetary arithmetic overflowed."]
    #[error("node-wallet amount overflow")]
    AmountOverflow,
    #[doc = r" Journal planning failed."]
    #[error("node-wallet journal planning failed: {0}")]
    Plan(String),
}
