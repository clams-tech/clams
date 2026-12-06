#![doc = r" Pure remaining owner-pool holdings with explicit supporting history and valuation."]
mod calculation;
mod inputs;
mod output;

pub use calculation::{
    HoldingsSnapshotInput, build_holdings_report, build_holdings_report_from_snapshot,
    build_holdings_report_from_snapshot_with_rows,
};
pub use inputs::{
    HoldingsContext, HoldingsError, HoldingsLimits, HoldingsRowSelection, HoldingsValuation,
};
pub use output::{HoldingGain, HoldingRow, HoldingsReport, HoldingsTotals};
