#![doc = "Bitcoin transaction observation facts: ownership, outputs and value allocations."]
use std::collections::BTreeSet;

use ::bitcoin::{Amount as BitcoinAmount, BlockHash, Network, OutPoint, Script, Transaction, Txid};
use clams_ledger::{ConnectionId, DateTime, Utc};
use thiserror::Error;
mod ownership;
pub use ownership::Confirmation;
pub use ownership::InputFact;
pub use ownership::InputPurpose;
pub use ownership::OutputPurpose;
pub use ownership::Ownership;
pub use ownership::OwnershipScope;
pub use ownership::SpecializedPurpose;

mod output_evidence;
pub use output_evidence::LocalValueAllocation;
pub use output_evidence::OutputEvidence;
pub use output_evidence::OutputFact;
pub use output_evidence::PrevoutEvidence;

mod allocations;
pub use allocations::CoinbaseDisposition;
pub use allocations::CollaborativeAllocation;
pub use allocations::InternalValueAllocation;
pub use allocations::OutsideScopeAllocation;
pub use allocations::TransactionObservation;
pub use allocations::TransactionProvenance;

mod allocation_derivation;
pub use allocation_derivation::derive_collaborative_allocation;

mod observation;

mod validation;
pub use validation::FactsError;
pub use validation::is_proven_burn;
pub(super) use validation::validate_inputs;
use validation::validate_ownership;

mod allocation_validation;
use allocation_validation::known_input_total;
use allocation_validation::output_total;
pub(super) use allocation_validation::validate_allocation;
pub(super) use allocation_validation::validate_outputs;

mod arithmetic;
use arithmetic::checked_add;
use arithmetic::checked_sum;
