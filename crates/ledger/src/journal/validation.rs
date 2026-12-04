#![doc = r" Journal balance validation: unique lines, totals and errors."]

use super::{AssetTotals, EntrySide, Posting};
use crate::{Amount, AmountError, AssetId, JournalId, LineId};
use std::collections::{BTreeMap, btree_map::Entry};
use thiserror::Error;

pub(super) fn validate_unique_lines(postings: &[Posting]) -> Result<(), JournalError> {
    for lines in postings.windows(2) {
        if let Some((first, second)) = lines.first().zip(lines.get(1))
            && first.line_id == second.line_id
        {
            return Err(JournalError::DuplicateLineId(first.line_id.clone()));
        }
    }
    Ok(())
}

pub(super) fn calculate_totals(postings: &[Posting]) -> Result<Vec<AssetTotals>, JournalError> {
    let Some(first) = postings.first() else {
        return Ok(Vec::new());
    };
    if let Some(single) = accumulate_single_asset(first, postings)? {
        return Ok(vec![single]);
    }
    finish_totals(accumulate_postings(postings)?)
}

fn accumulate_single_asset(
    first: &Posting,
    postings: &[Posting],
) -> Result<Option<AssetTotals>, JournalError> {
    let asset_id = first.asset_id;
    let precision = first.amount.precision();
    let zero = Amount::zero(precision).map_err(|source| JournalError::Amount {
        asset_id,
        side: first.side,
        source,
    })?;
    let mut debits = zero;
    let mut credits = zero;
    for posting in postings {
        if posting.asset_id != asset_id {
            return Ok(None);
        }
        let actual = posting.amount.precision();
        if actual != precision {
            return Err(JournalError::InconsistentPrecision {
                asset_id,
                expected: precision,
                actual,
            });
        }
        let total = match posting.side {
            EntrySide::Debit => &mut debits,
            EntrySide::Credit => &mut credits,
        };
        *total = total
            .checked_add(posting.amount)
            .map_err(|source| JournalError::Amount {
                asset_id,
                side: posting.side,
                source,
            })?;
    }
    if debits != credits {
        return Err(JournalError::Unbalanced {
            asset_id,
            debits,
            credits,
        });
    }
    Ok(Some(AssetTotals {
        asset_id,
        debits,
        credits,
    }))
}

fn accumulate_postings(
    postings: &[Posting],
) -> Result<BTreeMap<AssetId, RunningTotals>, JournalError> {
    let mut running = BTreeMap::new();
    for posting in postings {
        let actual = posting.amount.precision();
        let asset_totals = match running.entry(posting.asset_id) {
            Entry::Vacant(entry) => {
                let zero = Amount::zero(actual).map_err(|source| JournalError::Amount {
                    asset_id: posting.asset_id,
                    side: posting.side,
                    source,
                })?;
                entry.insert(RunningTotals {
                    precision: actual,
                    debits: zero,
                    credits: zero,
                })
            }
            Entry::Occupied(entry) => {
                let expected = entry.get().precision;
                if expected != actual {
                    return Err(JournalError::InconsistentPrecision {
                        asset_id: posting.asset_id,
                        expected,
                        actual,
                    });
                }
                entry.into_mut()
            }
        };
        let total = match posting.side {
            EntrySide::Debit => &mut asset_totals.debits,
            EntrySide::Credit => &mut asset_totals.credits,
        };
        *total = total
            .checked_add(posting.amount)
            .map_err(|source| JournalError::Amount {
                asset_id: posting.asset_id,
                side: posting.side,
                source,
            })?;
    }
    Ok(running)
}

fn finish_totals(
    running: BTreeMap<AssetId, RunningTotals>,
) -> Result<Vec<AssetTotals>, JournalError> {
    let mut totals = Vec::with_capacity(running.len());
    for (asset_id, asset_totals) in running {
        if asset_totals.debits != asset_totals.credits {
            return Err(JournalError::Unbalanced {
                asset_id,
                debits: asset_totals.debits,
                credits: asset_totals.credits,
            });
        }
        totals.push(AssetTotals {
            asset_id,
            debits: asset_totals.debits,
            credits: asset_totals.credits,
        });
    }
    Ok(totals)
}

#[doc = r" A failure to construct or order validated journal groups."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum JournalError {
    #[doc = r" The journal has no posting lines."]
    #[error("journal group must contain at least one posting")]
    EmptyGroup,
    #[doc = r" Two lines within the journal use the same identifier."]
    #[error("duplicate posting line id `{0}`")]
    DuplicateLineId(LineId),
    #[doc = r" Lines for one asset disagree about its fixed precision."]
    #[error("asset {asset_id} has inconsistent precision: expected {expected}, found {actual}")]
    InconsistentPrecision {
        #[doc = r" Asset whose posting lines disagree."]
        asset_id: AssetId,
        #[doc = r" Precision established by the asset's first canonical line."]
        expected: u8,
        #[doc = r" Precision found on a later canonical line."]
        actual: u8,
    },
    #[doc = r" An exact debit or credit total could not be represented."]
    #[error("could not total {} postings for asset {asset_id}: {source}", side.as_str())]
    Amount {
        #[doc = r" Asset being totaled when arithmetic failed."]
        asset_id: AssetId,
        #[doc = r" Side being totaled when arithmetic failed."]
        side: EntrySide,
        #[doc = r" Exact amount error that caused the failure."]
        #[source]
        source: AmountError,
    },
    #[doc = r" Debit and credit totals differ for an asset."]
    #[error("asset {asset_id} is unbalanced: debits {debits}, credits {credits}")]
    Unbalanced {
        #[doc = r" Asset whose totals differ."]
        asset_id: AssetId,
        #[doc = r" Exact debit total for the asset."]
        debits: Amount,
        #[doc = r" Exact credit total for the asset."]
        credits: Amount,
    },
    #[doc = r" More than one group uses the same journal identifier."]
    #[error("duplicate journal `{0}`")]
    DuplicateJournal(JournalId),
}

#[derive(Debug, Clone, Copy)]
struct RunningTotals {
    precision: u8,
    debits: Amount,
    credits: Amount,
}
