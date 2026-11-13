#![doc = "Reconciliation of Bitcoin observations from several sources into one resolved transaction."]
use std::collections::{BTreeMap, BTreeSet};

use ::bitcoin::{Network, OutPoint, Txid};
use clams_ledger::ConnectionId;
use thiserror::Error;

use super::facts::{
    CollaborativeAllocation, Confirmation, FactsError, InputFact, InputPurpose, OutputFact,
    OutputPurpose, Ownership, OwnershipScope, TransactionObservation, TransactionProvenance,
    validate_allocation, validate_inputs, validate_outputs,
};
mod model;
pub use model::ReconcileError;
pub use model::ResolvedBitcoinTransaction;

mod merge;
pub use merge::reconcile_observations;

mod conflicts;
pub use conflicts::ConflictingSpend;
pub use conflicts::SpendConflict;
pub use conflicts::detect_spend_conflicts;
use conflicts::one_value;
use conflicts::optional_one_value;
