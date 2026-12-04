#![doc = r" Typed Bitcoin transaction evidence, reconciliation, and journal planning."]

mod evidence;
mod facts;
pub use evidence::TransactionEvidence;
mod plan;
mod reconcile;

pub use ::bitcoin::{BlockHash, Network, OutPoint, TxOut, Txid};
pub use facts::{
    CoinbaseDisposition, CollaborativeAllocation, Confirmation, FactsError, InputFact,
    InputPurpose, InternalValueAllocation, LocalValueAllocation, OutputEvidence, OutputFact,
    OutputPurpose, OutsideScopeAllocation, Ownership, OwnershipScope, PrevoutEvidence,
    SpecializedPurpose, TransactionObservation, TransactionProvenance,
    derive_collaborative_allocation, is_proven_burn,
};
pub use plan::{
    MAX_ORDINARY_BITCOIN_FLOW_ITEMS, OrdinaryBitcoinFlow, OrdinaryBitcoinFlowOutcome, PlanError,
    PlanOutcome, ReviewReason, SkipReason, decompose_ordinary_bitcoin_transaction,
    plan_bitcoin_transaction, plan_node_wallet_external_receipt_at, plan_node_wallet_withdrawal,
};
pub use reconcile::{
    ConflictingSpend, ReconcileError, ResolvedBitcoinTransaction, SpendConflict,
    detect_spend_conflicts, reconcile_observations,
};


#[doc = "Original principal counterleg identity for one Bitcoin transaction output."]
#[must_use]
pub fn output_counterparty_line(vout: u32) -> String {
    format!("output:{vout}:counterparty")
}
