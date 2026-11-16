#![doc = "Balanced activity of a managed provider's deposit and credit accounts, such as bank and card accounts: the validated record, its journal plan, transfer pairing and issues."]

mod error;
mod issue;
mod legs;
mod pairing;
mod plan;
mod record;

pub use error::ManagedBalanceError;
pub use issue::{
    ManagedBalanceIssue, ManagedBalanceJournal, ManagedBalanceOutcome, ManagedBalancePosting,
};
pub use pairing::plan_managed_balance_activities;
pub use record::{
    BalanceEffect, MAX_CATEGORY_BYTES, MAX_DESCRIPTION_BYTES, MAX_LEG_ID_BYTES, MAX_LEGS,
    MAX_LINK_KEY_BYTES, MAX_SOURCE_ID_BYTES, ManagedAccountKind, ManagedBalanceActivity,
    ManagedBalanceActivityInput, ManagedBalanceLeg, ManagedLegTarget,
};
