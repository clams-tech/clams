#![doc = r" Consolidation of balance totals into rows and trial balances."]

use super::{
    AccountAssetBalance, AccountAssetKey, AssetTrialBalance, BalanceArithmetic, BalanceError,
    BalanceKey, BalanceRow, NetBalance, RunningTotals, movement_totals,
};
use crate::{Amount, AssetId};
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};

pub(super) fn build_balance_rows(
    movement_by_key: &BTreeMap<BalanceKey, RunningTotals>,
    opening_by_key: &BTreeMap<BalanceKey, NetBalance>,
    precision_by_asset: &BTreeMap<AssetId, u8>,
    known_opening: bool,
) -> Result<Vec<BalanceRow>, BalanceError> {
    let keys: BTreeSet<_> = movement_by_key
        .keys()
        .chain(opening_by_key.keys())
        .copied()
        .collect();
    let mut rows = Vec::with_capacity(keys.len());
    for key in keys {
        let precision = precision_by_asset[&key.asset];
        let zero = Amount::zero(precision).map_err(|source| BalanceError::Amount {
            asset_id: key.asset,
            operation: BalanceArithmetic::Consolidation,
            source,
        })?;
        let movements = movement_by_key.get(&key).copied().unwrap_or(RunningTotals {
            debits: zero,
            credits: zero,
        });
        let opening = known_opening.then(|| {
            opening_by_key.get(&key).copied().unwrap_or(NetBalance {
                side: None,
                amount: zero,
            })
        });
        let mut observed = movements;
        if let Some(opening) = opening {
            observed.add_position(
                opening,
                key.asset,
                BalanceArithmetic::ObservedDebit,
                BalanceArithmetic::ObservedCredit,
            )?;
        }
        let observed_net =
            NetBalance::from_totals(observed.debits, observed.credits).map_err(|source| {
                BalanceError::Amount {
                    asset_id: key.asset,
                    operation: BalanceArithmetic::Consolidation,
                    source,
                }
            })?;
        rows.push(BalanceRow {
            key,
            movements: movement_totals(movements, key.asset, BalanceArithmetic::Consolidation)?,
            opening,
            observed_net,
        });
    }
    Ok(rows)
}

pub(super) fn consolidate_account_assets(
    balances: &[BalanceRow],
) -> Result<Vec<AccountAssetBalance>, BalanceError> {
    let mut totals: BTreeMap<
        AccountAssetKey,
        (RunningTotals, Option<RunningTotals>, RunningTotals),
    > = BTreeMap::new();
    for row in balances {
        let key = AccountAssetKey::new(row.key.account, row.key.asset);
        let entry = match totals.entry(key) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let movements = RunningTotals::zero(key.asset, row.movements.debits.precision())?;
                let observed = movements;
                let opening = row.opening.map(|_| movements);
                entry.insert((movements, opening, observed))
            }
        };
        entry
            .0
            .add_movements(row.movements, key.asset, BalanceArithmetic::Consolidation)?;
        if let (Some(opening_totals), Some(opening)) = (&mut entry.1, row.opening) {
            opening_totals.add_position(
                opening,
                key.asset,
                BalanceArithmetic::Consolidation,
                BalanceArithmetic::Consolidation,
            )?;
        }
        entry.2.add_position(
            row.observed_net,
            key.asset,
            BalanceArithmetic::Consolidation,
            BalanceArithmetic::Consolidation,
        )?;
    }
    totals
        .into_iter()
        .map(|(key, (movements, opening, observed))| {
            finalize_account_asset(key, movements, opening, observed)
        })
        .collect()
}

fn finalize_account_asset(
    key: AccountAssetKey,
    movement_accumulation: RunningTotals,
    opening_totals: Option<RunningTotals>,
    observed_totals: RunningTotals,
) -> Result<AccountAssetBalance, BalanceError> {
    let movements = movement_totals(
        movement_accumulation,
        key.asset,
        BalanceArithmetic::Consolidation,
    )?;
    let opening = opening_totals
        .map(|opening| NetBalance::from_totals(opening.debits, opening.credits))
        .transpose()
        .map_err(|source| BalanceError::Amount {
            asset_id: key.asset,
            operation: BalanceArithmetic::Consolidation,
            source,
        })?;
    let observed_net = NetBalance::from_totals(observed_totals.debits, observed_totals.credits)
        .map_err(|source| BalanceError::Amount {
            asset_id: key.asset,
            operation: BalanceArithmetic::Consolidation,
            source,
        })?;
    Ok(AccountAssetBalance {
        key,
        movements,
        opening,
        observed_net,
    })
}

pub(super) fn build_trial_balances(
    account_assets: &[AccountAssetBalance],
) -> Result<Vec<AssetTrialBalance>, BalanceError> {
    let mut totals: BTreeMap<AssetId, (RunningTotals, RunningTotals)> = BTreeMap::new();
    for row in account_assets {
        let asset_id = row.key.asset;
        let entry = match totals.entry(asset_id) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let movements = RunningTotals::zero(asset_id, row.movements.debits.precision())?;
                entry.insert((movements, movements))
            }
        };
        entry
            .0
            .add_movements(row.movements, asset_id, BalanceArithmetic::TrialBalance)?;
        entry.1.add_position(
            row.observed_net,
            asset_id,
            BalanceArithmetic::TrialBalance,
            BalanceArithmetic::TrialBalance,
        )?;
    }
    totals
        .into_iter()
        .map(|(asset_id, (movements, observed))| {
            Ok(AssetTrialBalance {
                asset_id,
                movements: movement_totals(movements, asset_id, BalanceArithmetic::TrialBalance)?,
                observed_debits: observed.debits,
                observed_credits: observed.credits,
            })
        })
        .collect()
}
