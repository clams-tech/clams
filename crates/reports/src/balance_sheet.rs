#![doc = r" Pure native-asset balance sheet over an existing account-balance projection."]
#![doc = r""]
#![doc = r" The report retains every account kind as audit evidence while presenting"]
#![doc = r" exact per-asset statement totals. It does not value assets, close earnings,"]
#![doc = r" invent equity postings, or upgrade incomplete observations to known balances."]

mod build;
mod errors;
mod report;

pub use build::build_balance_sheet_report;
pub use errors::{BalanceSheetArithmetic, BalanceSheetError};
pub use report::{BalanceSheetAssetTotals, BalanceSheetReport};
