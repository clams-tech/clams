#![doc = r" Account balances report errors."]

use clams_ledger::{AccountId, AmountError, AssetId, ConnectionId};
use thiserror::Error;

#[doc = r" Quantity operation that failed during subtree consolidation."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountBalanceArithmetic {
    #[doc = r" Gross debit movement addition."]
    MovementDebit,
    #[doc = r" Gross credit movement addition."]
    MovementCredit,
    #[doc = r" Opening stock net addition."]
    Opening,
    #[doc = r" Observed position net addition."]
    ObservedNet,
}

impl std::fmt::Display for AccountBalanceArithmetic {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::MovementDebit => "debit movement",
            Self::MovementCredit => "credit movement",
            Self::Opening => "opening balance",
            Self::ObservedNet => "observed net",
        })
    }
}

#[doc = r" Contextual validation or exact calculation failure; no report is returned."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AccountBalanceError {
    #[doc = r" A projection account is absent from the chart."]
    #[error("account {account_id} for asset {asset_id} is absent from the chart")]
    MissingAccount {
        #[doc = r" Referenced account."]
        account_id: AccountId,
        #[doc = r" Referenced asset."]
        asset_id: AssetId,
    },
    #[doc = r" A referenced asset lacks display metadata."]
    #[error("asset {asset_id} on account {account_id} lacks metadata")]
    MissingAsset {
        #[doc = r" Affected account."]
        account_id: AccountId,
        #[doc = r" Missing asset."]
        asset_id: AssetId,
    },
    #[doc = r" The metadata unit precision differs from the ledger quantity."]
    #[error(
        "asset {asset_id} on account {account_id} has quantity precision {actual}, metadata precision {expected}"
    )]
    AssetPrecisionMismatch {
        #[doc = r" Affected account."]
        account_id: AccountId,
        #[doc = r" Affected asset."]
        asset_id: AssetId,
        #[doc = r" Metadata precision."]
        expected: u8,
        #[doc = r" Quantity precision."]
        actual: u8,
    },
    #[doc = r" A requested connection alternative lacks metadata."]
    #[error("connection {connection_id} on account {account_id}, asset {asset_id}, lacks metadata")]
    MissingConnection {
        #[doc = r" Affected account."]
        account_id: AccountId,
        #[doc = r" Affected asset."]
        asset_id: AssetId,
        #[doc = r" Missing connection."]
        connection_id: ConnectionId,
    },
    #[doc = r" Exact subtree arithmetic failed."]
    #[error("account {account_id}, asset {asset_id}, {operation}: {source}")]
    Arithmetic {
        #[doc = r" Subtree root being accumulated."]
        account_id: AccountId,
        #[doc = r" Affected asset."]
        asset_id: AssetId,
        #[doc = r" Failed operation."]
        operation: AccountBalanceArithmetic,
        #[doc = r" Exact amount failure."]
        #[source]
        source: AmountError,
    },
}
