#![doc = "Types shared by every chain-archive sync: the script plan, member progress, tip comparison, reorg reads and the outcome."]
mod found;
mod full;
mod outcome;
mod plan;
mod reorg;
mod source;
mod tip;

pub use clams_storage_sqlite::{ChainTip, Coverage, StopReason};
pub(crate) use found::{Found, prevouts};
pub(crate) use full::{ScanPosition, stage};
pub use outcome::{ChainSyncKind, ChainSyncOutcome, SyncStats};
pub use plan::MemberSpec;
pub(crate) use plan::{
    MemberProgress, Window, checkpoint_due, checkpoint_fits, initial_progress, plan_round, reopen,
    verdict,
};
pub(crate) use reorg::{fork_start, vanished};
pub(crate) use source::{ArchivePlan, ChainPlan, ScriptSource};
pub use source::{DeriveError, ScriptEntry};
pub(crate) use tip::{TipRelation, chain_tip, has_rows_above_tip, needs_stored_header, relate};
