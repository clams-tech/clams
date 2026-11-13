#![doc = r" Pure remaining owner-pool holdings with explicit supporting history and valuation."]
mod calculation;
mod inputs;
mod output;

pub use calculation::build_holdings_report;
pub use inputs::{HoldingsContext, HoldingsError, HoldingsLimits, HoldingsValuation};
pub use output::{HoldingGain, HoldingRow, HoldingsReport, HoldingsTotals};
