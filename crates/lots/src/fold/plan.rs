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
    pub(super) increase_total: i128,
}

pub(super) fn plan<E: std::error::Error + 'static>(
    journal: &JournalInput,
) -> Result<Plan, FoldError<E>> {
    let Net {
        increases,
        decreases,
        fee_total,
    } = net_positions(journal)?;
    let increase_total = increases.values().try_fold(0_i128, |sum, value| {
        sum.checked_add(*value)
            .ok_or_else(|| FoldError::Precision(journal.id.clone()))
    })?;
    let (spends, acquisitions) = match_transfers(increases, decreases, fee_total);
    Ok(Plan {
        spends,
        acquisitions,
        increase_total,
    })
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

fn match_transfers(
    mut increases: BTreeMap<String, i128>,
    decreases: BTreeMap<String, i128>,
    mut fee_remaining: i128,
) -> (Vec<Spend>, Vec<(String, i128)>) {
    let mut spends = Vec::new();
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
        let fee = left.min(fee_remaining);
        fee_remaining = fee_remaining.saturating_sub(fee);
        spends.push(Spend {
            custody,
            gross,
            credits,
            fee,
            principal: left.saturating_sub(fee),
        });
    }
    let acquisitions = increases
        .into_iter()
        .filter(|(_, quantity)| *quantity > 0)
        .collect();
    (spends, acquisitions)
}
