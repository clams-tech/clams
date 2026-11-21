#![doc = r" Pure planning of reconciled Bitcoin transactions into account-independent journals."]

use std::collections::BTreeSet;

use clams_ledger::{Amount, AssetId, ConnectionId, EntrySide, IdError, JournalId, LineId};
use thiserror::Error;

use crate::activity::{AccountRole, ActivityKind, JournalPlan, PostingIntent};

use super::{
    CollaborativeAllocation, InputPurpose, OutPoint, OutputPurpose, Ownership,
    ResolvedBitcoinTransaction, SpecializedPurpose,
};
mod dispatch;
pub use dispatch::PlanError;
pub use dispatch::PlanOutcome;
pub use dispatch::ReviewReason;
pub use dispatch::SkipReason;
pub use dispatch::plan_bitcoin_transaction;

mod withdrawal;
pub use withdrawal::plan_node_wallet_withdrawal;
mod ordinary;
pub use ordinary::{
    MAX_ORDINARY_BITCOIN_FLOW_ITEMS, OrdinaryBitcoinFlow, OrdinaryBitcoinFlowOutcome,
    decompose_ordinary_bitcoin_transaction, plan_node_wallet_external_receipt_at,
};

mod flows;
use flows::plan_allocated;
use flows::plan_ordinary_spend;
use flows::plan_receive;

mod postings;
use postings::checked_add;
use postings::classify_allocation;
use postings::finish_plan;
use postings::output_total;
use postings::posting;
