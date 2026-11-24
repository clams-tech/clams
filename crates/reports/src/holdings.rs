#![doc = r" Pure remaining owner-pool holdings with explicit supporting history and valuation."]
mod calculation;
mod inputs;
mod output;

pub use calculation::{
    HoldingsSnapshotInput, build_holdings_report, build_holdings_report_from_snapshot,
};
pub use inputs::{HoldingsContext, HoldingsError, HoldingsLimits, HoldingsValuation};
pub use output::{HoldingGain, HoldingRow, HoldingsReport, HoldingsTotals};
