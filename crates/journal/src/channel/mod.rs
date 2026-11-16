#![doc = r" Pure, evidence-driven Lightning channel lifecycle journals."]
#![doc = r""]
#![doc = r" A channel transaction is never identified from output value alone. Callers"]
#![doc = r" normalize the complete Bitcoin transaction, attach the role tag the node or"]
#![doc = r" wallet reported to every input and output (trusted, not proven), and"]
#![doc = r" explicitly allocate every miner fee. Lifecycle planners then validate channel"]
#![doc = r" and outpoint cross-links before producing account-independent journal plans."]

mod facts;
mod identity;
pub mod movements;
mod node_wallet;
mod plan;

pub use crate::lightning::{SettlementLinkId, SettlementLinkIdError};
pub use facts::{
    ChannelClose, ChannelId, ChannelIdError, ChannelParty, ChannelTransaction, ClaimAccounting,
    ClaimKind, CloseAllocation, CloseKind, CloseParty, FeeAllocation, FeeSource, FeeTreatment,
    FundingChannel, FundingParty, InputDisposition, InputRole, LifecycleFactsError, OpeningPush,
    OutputDisposition, OutputRole, PartySide, PushTreatment,
};
pub use node_wallet::{NodeWalletFundingTime, NodeWalletFundingTimeError};
pub use plan::{
    ChannelPlanError, ChannelPlanOutcome, ChannelReviewReason, ChannelSkipReason,
    NodeWalletReceivedPush, plan_channel_close, plan_channel_funding,
    plan_node_wallet_channel_funding, plan_node_wallet_received_push,
};

mod node_wallet_breach;
mod node_wallet_claim_spend;
mod node_wallet_close;
mod node_wallet_legs;
pub use node_wallet_breach::{
    NodeWalletBreach, NodeWalletBreachOutcome, plan_node_wallet_breach_close,
};
pub use node_wallet_claim_spend::{
    MAX_NODE_WALLET_CLAIM_SPEND_LEGS, NodeWalletClaim, NodeWalletClaimSpend,
    NodeWalletClaimSpendKind, NodeWalletClaimSpendOutcome, plan_node_wallet_claim_spend,
};
pub use node_wallet_close::{
    MAX_NODE_WALLET_CLOSE_OUTPUTS, NodeWalletClose, NodeWalletCloseOutcome, plan_node_wallet_close,
};
