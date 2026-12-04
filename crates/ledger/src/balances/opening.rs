#![doc = r" Opening balance entries and their validation."]

use super::{
    BalanceArithmetic, BalanceError, BalanceKey, NetBalance, RunningTotals, add_amount,
    running_totals,
};
use crate::{AssetId, EntrySide, JournalId, Timestamp};
use std::collections::BTreeMap;

#[doc = r" One sparse, non-zero balance in an opening snapshot."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpeningBalanceEntry {
    pub(super) key: BalanceKey,
    pub(super) net: NetBalance,
}

impl OpeningBalanceEntry {
    #[doc = r" Constructs a sparse opening entry."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`BalanceError::ZeroOpeningEntry`] when `net` is zero. Omit zero"]
    #[doc = r" entries from the sparse snapshot instead."]
    pub const fn try_new(key: BalanceKey, net: NetBalance) -> Result<Self, BalanceError> {
        if net.is_zero() {
            return Err(BalanceError::ZeroOpeningEntry { key });
        }
        Ok(Self { key, net })
    }

    #[doc = r" Returns the concrete balance key."]
    #[must_use]
    pub const fn key(self) -> BalanceKey {
        self.key
    }

    #[doc = r" Returns the opening net debit or credit amount."]
    #[must_use]
    pub const fn net(self) -> NetBalance {
        self.net
    }
}

#[doc = r" A dated, auditable opening-balance snapshot."]
#[doc = r""]
#[doc = r" The reference identifies the source snapshot. Entries are sparse: omission"]
#[doc = r" asserts zero only when the caller knows the snapshot completely covers the"]
#[doc = r" same account, asset, connection, and source scope as the journals supplied"]
#[doc = r" to [`super::calculate_balances`]. This type cannot prove that external assertion."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpeningBalances {
    pub(super) reference: JournalId,
    pub(super) as_of: Timestamp,
    pub(super) entries: Vec<OpeningBalanceEntry>,
}

impl OpeningBalances {
    #[doc = r" Validates and canonicalizes a sparse opening snapshot."]
    #[doc = r""]
    #[doc = r" Entries are stored in ascending [`BalanceKey`] order. An empty snapshot"]
    #[doc = r" is a valid explicit zero opening. Every represented asset must use one"]
    #[doc = r" precision and its net debit and credit balances must equal exactly."]
    #[doc = r" Validation uses `O(o log o)` time and `O(o)` auxiliary memory for `o`"]
    #[doc = r" entries. Callers must bound already-materialized snapshot input at their"]
    #[doc = r" ingestion boundary; this constructor adds no arbitrary entry limit."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`BalanceError`] for duplicate keys, mixed precision, unbalanced"]
    #[doc = r" assets, or arithmetic overflow."]
    pub fn try_new(
        reference: JournalId,
        as_of: Timestamp,
        mut entries: Vec<OpeningBalanceEntry>,
    ) -> Result<Self, BalanceError> {
        sort_and_validate_unique_keys(&mut entries)?;
        let totals = opening_totals(&entries)?;
        validate_balanced_assets(totals)?;

        Ok(Self {
            reference,
            as_of,
            entries,
        })
    }

    #[doc = r" Returns the stable caller-supplied snapshot reference."]
    #[must_use]
    pub const fn reference(&self) -> &JournalId {
        &self.reference
    }

    #[doc = r" Returns the inclusive timestamp represented by the snapshot."]
    #[must_use]
    pub const fn as_of(&self) -> Timestamp {
        self.as_of
    }

    #[doc = r" Returns sparse entries in deterministic key order."]
    #[must_use]
    pub fn entries(&self) -> &[OpeningBalanceEntry] {
        &self.entries
    }
}

fn sort_and_validate_unique_keys(entries: &mut [OpeningBalanceEntry]) -> Result<(), BalanceError> {
    entries.sort_by_key(|entry| entry.key);
    for pair in entries.windows(2) {
        if let Some((first, second)) = pair.first().zip(pair.get(1))
            && first.key == second.key
        {
            return Err(BalanceError::DuplicateOpeningKey { key: first.key });
        }
    }
    Ok(())
}

fn opening_totals(
    entries: &[OpeningBalanceEntry],
) -> Result<BTreeMap<AssetId, RunningTotals>, BalanceError> {
    let mut totals: BTreeMap<AssetId, RunningTotals> = BTreeMap::new();
    for entry in entries {
        let amount = entry.net.amount();
        let running = running_totals(&mut totals, entry.key.asset, amount.precision())?;
        match entry.net.side() {
            Some(EntrySide::Debit) => add_amount(
                &mut running.debits,
                amount,
                entry.key.asset,
                BalanceArithmetic::OpeningDebit,
            )?,
            Some(EntrySide::Credit) => add_amount(
                &mut running.credits,
                amount,
                entry.key.asset,
                BalanceArithmetic::OpeningCredit,
            )?,
            None => {
                return Err(BalanceError::ZeroOpeningEntry { key: entry.key });
            }
        }
    }
    Ok(totals)
}

fn validate_balanced_assets(totals: BTreeMap<AssetId, RunningTotals>) -> Result<(), BalanceError> {
    for (asset_id, totals) in totals {
        if totals.debits != totals.credits {
            return Err(BalanceError::UnbalancedOpening {
                asset_id,
                debits: totals.debits,
                credits: totals.credits,
            });
        }
    }
    Ok(())
}

#[doc = r" The caller's assertion about the starting position."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy)]
pub enum BalanceBasis<'a> {
    #[doc = r" The supplied history begins before any balance existed."]
    Inception,
    #[doc = r" The supplied snapshot establishes balances at its timestamp."]
    Opening(&'a OpeningBalances),
    #[doc = r" No starting position is known."]
    Unknown,
}

#[doc = r" The caller's assertion about journal coverage after the starting position."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JournalCoverage {
    #[doc = r" All journals in scope through the query timestamp are supplied."]
    Complete,
    #[doc = r" Some journals in scope are known to be missing."]
    Partial,
    #[doc = r" Coverage has not been established."]
    Unknown,
}

impl JournalCoverage {
    #[doc = r" Returns the stable lowercase label for this journal coverage."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Partial => "partial",
            Self::Unknown => "unknown",
        }
    }
}

#[doc = r" The owned starting-position provenance retained in a projection."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BalanceOrigin {
    #[doc = r" The caller asserted that history starts at inception."]
    Inception,
    #[doc = r" A dated snapshot establishes the starting position."]
    Opening {
        #[doc = r" Stable caller-supplied snapshot reference."]
        reference: JournalId,
        #[doc = r" Inclusive timestamp represented by the snapshot."]
        as_of: Timestamp,
    },
    #[doc = r" The starting position is unknown."]
    Unknown,
}

#[doc = r" Whether observed net amounts establish absolute closing balances."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BalanceStatus {
    #[doc = r" Starting position and subsequent journal coverage are both complete."]
    Complete,
    #[doc = r" Journals are known to be missing."]
    Incomplete,
    #[doc = r" Completeness cannot be determined from caller assertions."]
    Unknown,
}

impl BalanceStatus {
    #[doc = r" Returns the stable lowercase name of the balance status."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Incomplete => "incomplete",
            Self::Unknown => "unknown",
        }
    }
}
