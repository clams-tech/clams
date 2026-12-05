#![doc = "Projects validated ledger journals, balance projections, lot inventory outcomes and operating-profit events into deterministic report rows, and writes a general journal CSV. Each named report module owns its inputs, calculations, results, errors and encoders; shared metadata is exported from the crate root. The projection performs no I/O, and CSV encoders write only to a caller-supplied `std::io::Write`. Production dependencies exclude `clams-journal`."]
pub mod account_balances;
pub mod balance_history;
pub mod balance_sheet;
pub mod document;
pub mod flows;
pub mod holding_period;
pub mod journal_entries;
pub mod lightning_profitability;
pub mod lightning_yield;
mod metadata;
mod percentage;
pub mod realized_gains;
pub mod tax_year;
pub mod time_weighted;

pub use clams_ledger::{
    CoverageError, InputCoverage, MAX_ISSUE_TEXT_BYTES, ReportCoverage, ReportIssue,
    ReportIssueKind, ReportIssueSummary, ReportStatus,
};
pub use metadata::{
    AccountMetadata, AssetMetadata, ConnectionMetadata, MAX_METADATA_TEXT_BYTES, MetadataError,
    ReportMetadata, build_report_metadata,
};

#[doc = r" Network label for journals, balances and lot pools whose source network is not retained."]
pub const UNSCOPED_NETWORK: &str = "unscoped";

#[doc = r" Remaining owner-pool holdings and optional explicit valuation."]
pub mod holdings;
pub mod portfolio_history;
