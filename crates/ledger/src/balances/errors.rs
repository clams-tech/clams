#![doc = r" Balance arithmetic errors."]

use super::BalanceKey;
use crate::{Amount, AmountError, AssetId, JournalId, Timestamp};
use thiserror::Error;

#[doc = r" The arithmetic being performed when a balance calculation failed."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BalanceArithmetic {
    #[doc = r" Summing opening debit balances."]
    OpeningDebit,
    #[doc = r" Summing opening credit balances."]
    OpeningCredit,
    #[doc = r" Summing debit journal movements."]
    MovementDebit,
    #[doc = r" Summing credit journal movements."]
    MovementCredit,
    #[doc = r" Combining an opening debit with debit movements."]
    ObservedDebit,
    #[doc = r" Combining an opening credit with credit movements."]
    ObservedCredit,
    #[doc = r" Consolidating concrete rows."]
    Consolidation,
    #[doc = r" Constructing per-asset trial totals."]
    TrialBalance,
}

impl std::fmt::Display for BalanceArithmetic {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::OpeningDebit => "opening debit total",
            Self::OpeningCredit => "opening credit total",
            Self::MovementDebit => "debit movement total",
            Self::MovementCredit => "credit movement total",
            Self::ObservedDebit => "observed debit balance",
            Self::ObservedCredit => "observed credit balance",
            Self::Consolidation => "consolidation",
            Self::TrialBalance => "trial balance",
        })
    }
}

#[doc = r" A failure to validate an opening snapshot or calculate balances."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BalanceError {
    #[doc = "A balance stream or projection row count exceeds the platform range."]
    #[error("balance stream or projection count overflowed")]
    CountOverflow,
    #[doc = r" An earlier operation failed; discard all provisional samples."]
    #[error("balance stream is poisoned by an earlier failure")]
    StreamPoisoned,
    #[doc = r" Journals must increase strictly by timestamp and identifier."]
    #[error("balance stream journals are not strictly ordered by timestamp and identifier")]
    StreamOrder,
    #[doc = r" Sample timestamps must increase strictly."]
    #[error("balance stream sample cutoffs are not strictly increasing")]
    SampleOrder,
    #[doc = r" A journal would alter an already emitted sample."]
    #[error("journal timestamp is at or before an already sampled cutoff")]
    PushAfterSample,
    #[doc = r" The accumulator already contains journals after this cutoff."]
    #[error("balance sample predates the latest supplied journal")]
    SampleBeforeLatestJournal,
    #[doc = r" A sparse opening snapshot contains an explicit zero entry."]
    #[error("opening balance for account {} asset {} connection {} is zero; omit sparse zero entries", .key.account_id(), .key.asset_id(), .key.connection_id())]
    ZeroOpeningEntry {
        #[doc = r" Concrete key whose opening amount is zero."]
        key: BalanceKey,
    },
    #[doc = r" An opening snapshot contains the same concrete key more than once."]
    #[error("duplicate opening balance key for account {} asset {} connection {}", .key.account_id(), .key.asset_id(), .key.connection_id())]
    DuplicateOpeningKey {
        #[doc = r" Duplicate concrete key."]
        key: BalanceKey,
    },
    #[doc = r" An asset uses more than one precision in the relevant inputs."]
    #[error("asset {asset_id} has inconsistent precision: expected {expected}, found {actual}")]
    InconsistentPrecision {
        #[doc = r" Asset with inconsistent precision."]
        asset_id: AssetId,
        #[doc = r" Precision established by the first relevant amount."]
        expected: u8,
        #[doc = r" Precision found later."]
        actual: u8,
    },
    #[doc = r" Opening net debit and credit balances differ for an asset."]
    #[error(
        "opening balances for asset {asset_id} are unbalanced: debits {debits}, credits {credits}"
    )]
    UnbalancedOpening {
        #[doc = r" Unbalanced asset."]
        asset_id: AssetId,
        #[doc = r" Sum of net debit balances."]
        debits: Amount,
        #[doc = r" Sum of net credit balances."]
        credits: Amount,
    },
    #[doc = r" More than one supplied group uses a journal identifier."]
    #[error("duplicate journal `{0}`")]
    DuplicateJournal(JournalId),
    #[doc = r" The query predates the opening snapshot."]
    #[error("balance cutoff {as_of} predates opening snapshot {opening_as_of}")]
    QueryBeforeOpening {
        #[doc = r" Requested inclusive cutoff."]
        as_of: Timestamp,
        #[doc = r" Snapshot timestamp."]
        opening_as_of: Timestamp,
    },
    #[doc = r" Exact balance arithmetic failed."]
    #[error("could not calculate {operation} for asset {asset_id}: {source}")]
    Amount {
        #[doc = r" Asset being calculated."]
        asset_id: AssetId,
        #[doc = r" Arithmetic operation being performed."]
        operation: BalanceArithmetic,
        #[doc = r" Exact amount error."]
        #[source]
        source: AmountError,
    },
}
