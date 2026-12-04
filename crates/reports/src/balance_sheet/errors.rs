#![doc = r" Balance sheet errors."]

use clams_ledger::{AmountError, AssetId};
use thiserror::Error;

use crate::account_balances::AccountBalanceError;

#[doc = r" Statement total whose exact accumulation failed."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BalanceSheetArithmetic {
    #[doc = r" Asset-account net positions."]
    Assets,
    #[doc = r" Liability-account net positions."]
    Liabilities,
    #[doc = r" Equity-account net positions."]
    Equity,
    #[doc = r" Income and expense net positions not closed into equity."]
    UnclosedEarnings,
    #[doc = r" Equity plus unclosed earnings."]
    TotalEquity,
    #[doc = r" Liabilities plus total equity."]
    TotalLiabilitiesAndEquity,
    #[doc = r" Combined accounting-equation residual."]
    Residual,
    #[doc = r" Fixed-precision zero initialization."]
    Initialize,
}

impl std::fmt::Display for BalanceSheetArithmetic {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Assets => "assets total",
            Self::Liabilities => "liabilities total",
            Self::Equity => "equity total",
            Self::UnclosedEarnings => "unclosed earnings",
            Self::TotalEquity => "total equity",
            Self::TotalLiabilitiesAndEquity => "total liabilities and equity",
            Self::Residual => "accounting-equation residual",
            Self::Initialize => "zero initialization",
        })
    }
}

#[doc = r" Balance-sheet validation or exact calculation failure."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BalanceSheetError {
    #[doc = r" The underlying account hierarchy projection failed."]
    #[error(transparent)]
    AccountBalances(#[from] AccountBalanceError),
    #[doc = r" Per-asset exact arithmetic failed."]
    #[error("asset {asset_id}, balance-sheet {operation}: {source}")]
    Arithmetic {
        #[doc = r" Asset whose totals could not be represented."]
        asset_id: AssetId,
        #[doc = r" Total being calculated."]
        operation: BalanceSheetArithmetic,
        #[doc = r" Exact amount failure."]
        #[source]
        source: AmountError,
    },
}
