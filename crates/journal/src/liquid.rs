#![doc = r" Exact acquired Liquid facts and deterministic per-wallet journal planning."]

use std::collections::{BTreeMap, BTreeSet};

use clams_ledger::{Amount, AssetId, ConnectionId, DateTime, EntrySide, JournalId, LineId, Utc};
use elements::{AssetId as LiquidAssetId, BlockHash};

use crate::movement::{self, Custody, Holding, MovementError, Quantity};
use crate::{AccountRole, JournalPlan, PostingIntent};
pub(crate) mod activity;
mod evidence;
pub use evidence::{
    LIQUID_ATOM_PRECISION, LiquidConfirmation, LiquidOwnership, MAX_LIQUID_ALLOCATIONS, OutputValue,
};

mod resolved;
pub use resolved::LiquidAssetBinding;
pub use resolved::LiquidError;
mod facts;
pub use facts::{LiquidPlanningFacts, LiquidPlanningInput, LiquidPlanningOutput};

mod allocations;
pub use allocations::LiquidAllocation;
pub use allocations::LiquidBurnShare;
pub use allocations::LiquidCounterparty;
pub use allocations::LiquidFeeShare;
pub use allocations::LiquidPlanOutcome;
pub use allocations::LiquidReviewReason;
pub use allocations::LiquidTransferAllocation;
use allocations::binding;
use allocations::bindings_for;

mod planning;
pub use planning::plan_liquid_transaction;
use planning::post;

mod plan;
use plan::plan_transaction_facts;

mod conservation;
use conservation::append_allocated_burns;
use conservation::append_allocated_fees;
use conservation::conserves_per_wallet_asset;
