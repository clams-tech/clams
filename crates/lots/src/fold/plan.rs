#![doc = r" Pure per-journal planning: which owned custody pays whom, what is spent and what is gained."]

use std::collections::BTreeMap;

use clams_ledger::{Amount, EntrySide};

use super::{FoldError, JournalInput};

pub(super) struct Spend {
    pub(super) custody: String,
    pub(super) gross: i128,
    pub(super) credits: Vec<(String, i128)>,
    pub(super) fee: i128,
    pub(super) principal: i128,
}

struct Net {
    increases: BTreeMap<String, i128>,
    decreases: BTreeMap<String, i128>,
    fee_total: i128,
}

pub(super) struct Plan {
    pub(super) spends: Vec<Spend>,
    pub(super) acquisitions: Vec<(String, i128)>,
}

pub(super) fn plan<E: std::error::Error + 'static>(
    journal: &JournalInput,
) -> Result<Plan, FoldError<E>> {
    let Net {
        increases,
        decreases,
        fee_total,
    } = net_positions(journal)?;
    match_transfers(increases, decreases, fee_total, &journal.id)
}

fn net_positions<E: std::error::Error + 'static>(
    journal: &JournalInput,
) -> Result<Net, FoldError<E>> {
    let mut net: BTreeMap<&str, i128> = BTreeMap::new();
    let mut fee_total = 0_i128;
    for posting in &journal.postings {
        let amount = mantissa(posting.amount, &journal.id)?;
        if posting.owned {
            let entry = net.entry(posting.custody.as_str()).or_default();
            *entry = match posting.side {
                EntrySide::Debit => entry.checked_add(amount),
                EntrySide::Credit => entry.checked_sub(amount),
            }
            .ok_or_else(|| FoldError::Precision(journal.id.clone()))?;
        } else if posting.fee && posting.side == EntrySide::Debit {
            fee_total = fee_total
                .checked_add(amount)
                .ok_or_else(|| FoldError::Precision(journal.id.clone()))?;
        }
    }
    let mut increases = BTreeMap::new();
    let mut decreases = BTreeMap::new();
    for (custody, value) in net {
        if value > 0 {
            increases.insert(custody.to_owned(), value);
        } else if value < 0 {
            decreases.insert(custody.to_owned(), value.saturating_neg());
        }
    }
    Ok(Net {
        increases,
        decreases,
        fee_total,
    })
}

fn mantissa<E: std::error::Error + 'static>(
    amount: Amount,
    journal: &str,
) -> Result<i128, FoldError<E>> {
    if amount.precision() != 3 {
        return Err(FoldError::Precision(journal.to_owned()));
    }
    Ok(amount.value().mantissa())
}

struct PendingSpend {
    custody: String,
    gross: i128,
    credits: Vec<(String, i128)>,
    left: i128,
}

fn match_transfers<E: std::error::Error + 'static>(
    mut increases: BTreeMap<String, i128>,
    decreases: BTreeMap<String, i128>,
    fee_total: i128,
    journal_id: &str,
) -> Result<Plan, FoldError<E>> {
    let mut pending = Vec::with_capacity(decreases.len());
    let mut total_left = 0_i128;
    for (custody, gross) in decreases {
        let mut left = gross;
        let mut credits = Vec::new();
        for (target, wanted) in &mut increases {
            let moved = left.min(*wanted);
            if moved > 0 {
                credits.push((target.clone(), moved));
                left = left.saturating_sub(moved);
                *wanted = wanted.saturating_sub(moved);
            }
        }
        total_left = total_left
            .checked_add(left)
            .ok_or_else(|| FoldError::Precision(journal_id.to_owned()))?;
        pending.push(PendingSpend {
            custody,
            gross,
            credits,
            left,
        });
    }
    let spends = allocate_fees(pending, fee_total.min(total_left), total_left)?;
    let acquisitions = increases
        .into_iter()
        .filter(|(_, quantity)| *quantity > 0)
        .collect();
    Ok(Plan {
        spends,
        acquisitions,
    })
}

fn allocate_fees<E: std::error::Error + 'static>(
    pending: Vec<PendingSpend>,
    fee_total: i128,
    total_left: i128,
) -> Result<Vec<Spend>, FoldError<E>> {
    let mut spends = Vec::with_capacity(pending.len());
    if fee_total == 0 || total_left == 0 {
        for item in pending {
            spends.push(Spend {
                custody: item.custody,
                gross: item.gross,
                credits: item.credits,
                fee: 0,
                principal: item.left,
            });
        }
        return Ok(spends);
    }
    let total_fee =
        Amount::from_msats(u64::try_from(fee_total).or(Err(crate::LotError::InvalidQuantity))?);
    let denominator =
        Amount::from_msats(u64::try_from(total_left).or(Err(crate::LotError::InvalidQuantity))?);
    let mut cumulative = 0_i128;
    let mut allocated_before = Amount::from_msats(0);
    for item in pending {
        let fee = if item.left == 0 {
            0
        } else {
            cumulative = cumulative.saturating_add(item.left);
            let through = total_fee
                .split_proportional_floor(
                    Amount::from_msats(
                        u64::try_from(cumulative).or(Err(crate::LotError::InvalidQuantity))?,
                    ),
                    denominator,
                )
                .map_err(crate::LotError::from)?
                .0;
            let share = through
                .checked_sub(allocated_before)
                .map_err(crate::LotError::from)?;
            allocated_before = through;
            share.value().mantissa()
        };
        spends.push(Spend {
            custody: item.custody,
            gross: item.gross,
            credits: item.credits,
            fee,
            principal: item.left.saturating_sub(fee),
        });
    }
    Ok(spends)
}
