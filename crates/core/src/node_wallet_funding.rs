#![doc = r" Historical LND channel openings prepared from explicit node-reported facts."]
#![doc = r""]
#![doc = r" This narrow path takes the node's channel record as reported, keeps node"]
#![doc = r" transaction time separate from generic active-chain confirmation evidence,"]
#![doc = r" and reuses the journal channel-funding planner for exact transaction"]
#![doc = r" ownership, fee, and conservation checks."]

mod dual;
mod prepare;
mod received;
mod record;
mod roles;
mod transaction;
mod types;


pub use prepare::prepare_node_wallet_funding;
pub use received::{
    NodeWalletReceivedPushInput, NodeWalletReceivedPushResult, prepare_node_wallet_received_push,
};
pub use types::{
    NodeReportedConfirmation, NodeWalletFundingDisposition, NodeWalletFundingError,
    NodeWalletFundingIdentity, NodeWalletFundingInput, NodeWalletFundingResult,
    NodeWalletFundingReviewReason, NodeWalletPeer, NodeWalletPushReview,
    NodeWalletTransactionReview,
};
