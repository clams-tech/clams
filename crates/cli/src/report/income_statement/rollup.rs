#![doc = "Hierarchical parent-account roll-ups for income statement presentation."]

use std::collections::BTreeMap;

use clams_chart::ChartOfAccounts;
use clams_ledger::{AccountId, Decimal};

use super::AccountTotals;
use crate::storage::CliResult;

#[doc = "One hierarchically ordered account row or parent subtotal in an income statement."]
pub(super) struct RolledAccount {
    pub key: String,
    pub depth: usize,
    pub id: AccountId,
    pub totals: AccountTotals,
    pub is_rollup: bool,
}

#[doc = "Rolls up child account totals into parent accounts in semantic-key hierarchy order."]
pub(super) fn rolled_up_accounts(
    accounts: &BTreeMap<AccountId, AccountTotals>,
    chart: &ChartOfAccounts,
) -> CliResult<Vec<RolledAccount>> {
    let mut subtotals = BTreeMap::<AccountId, (AccountTotals, usize)>::new();
    for (id, totals) in accounts {
        let mut current = chart.get(*id).and_then(clams_chart::Account::parent_id);
        while let Some(parent_id) = current {
            let entry = subtotals.entry(parent_id).or_default();
            merge_account_totals(&mut entry.0, totals)?;
            entry.1 = entry.1.saturating_add(1);
            current = chart
                .get(parent_id)
                .and_then(clams_chart::Account::parent_id);
        }
    }
    let mut combined = BTreeMap::<AccountId, (AccountTotals, bool)>::new();
    for (id, totals) in accounts {
        combined.insert(*id, (totals.clone(), false));
    }
    for (parent_id, (child_sum, child_count)) in subtotals {
        if let Some((direct, is_rollup)) = combined.get_mut(&parent_id) {
            merge_account_totals(direct, &child_sum)?;
            *is_rollup = true;
        } else if child_count > 1 {
            combined.insert(parent_id, (child_sum, true));
        }
    }
    let mut out = Vec::with_capacity(combined.len());
    for (id, (totals, is_rollup)) in combined {
        let key = chart
            .get(id)
            .map_or_else(|| id.to_string(), |acct| acct.key().as_str().to_owned());
        let depth = key.matches('.').count();
        out.push(RolledAccount {
            key,
            depth,
            id,
            totals,
            is_rollup,
        });
    }
    out.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(out)
}

fn merge_account_totals(target: &mut AccountTotals, add: &AccountTotals) -> CliResult<()> {
    target.posting_count = target.posting_count.saturating_add(add.posting_count);
    for (asset_id, val) in &add.native_by_asset {
        let slot = target
            .native_by_asset
            .entry(*asset_id)
            .or_insert(Decimal::ZERO);
        *slot = slot
            .checked_add(*val)
            .ok_or("income statement subtotal native overflow")?;
    }
    for (code, bucket) in &add.fiat {
        let slot = target.fiat.entry(code.clone()).or_default();
        slot.total = slot
            .total
            .checked_add(bucket.total)
            .ok_or("income statement subtotal fiat overflow")?;
        slot.priced_postings = slot.priced_postings.saturating_add(bucket.priced_postings);
        slot.unpriced_postings = slot
            .unpriced_postings
            .saturating_add(bucket.unpriced_postings);
        if slot.missing_rate_status.is_none() {
            slot.missing_rate_status = bucket.missing_rate_status;
        }
        if slot.next_command.is_none() {
            slot.next_command.clone_from(&bucket.next_command);
        }
    }
    Ok(())
}
