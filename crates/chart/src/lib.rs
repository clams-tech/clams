#![doc = "Pure chart-of-accounts layer. An `Account` pairs a ledger `AccountId` with a unique `SemanticKey`, a `DisplayLabel`, an `AccountKind`, an explicit `NormalBalance`, provenance and an optional parent. `ChartOfAccounts::try_new` validates the whole snapshot (duplicates, missing parents, cycles, kind changes, depth above `MAX_ACCOUNT_DEPTH`) and exposes lookups in deterministic semantic-key order. It performs no I/O and has no mutation or deletion policy."]
mod account;
mod chart;
mod error;
mod standard;
mod text;

pub use account::{Account, AccountKind, NormalBalance, Provenance};
pub use chart::{ChartOfAccounts, MAX_ACCOUNT_DEPTH};
pub use clams_ledger::AccountId;
pub use error::{
    ChartError, DisplayLabelError, MissingStandardAccountError, SemanticKeyError,
    StandardAccountDefinitionError, StandardAccountError,
};
pub use standard::{
    AssetAccount, EquityAccount, ExpenseAccount, IncomeAccount, LATEST_STANDARD_CHART_VERSION,
    LiabilityAccount, StandardAccount, StandardChartVersion, standard_chart,
    validate_standard_accounts,
};
pub use text::{DisplayLabel, MAX_DISPLAY_LABEL_CHARS, MAX_SEMANTIC_KEY_BYTES, SemanticKey};
