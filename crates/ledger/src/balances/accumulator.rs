#![doc = r" The accumulator that folds postings into balance totals up to a cutoff."]

use super::{
    BalanceArithmetic, BalanceBasis, BalanceError, BalanceKey, BalanceMovement, BalanceOrigin,
    BalanceProjection, BalanceStatus, JournalCoverage, NetBalance, RunningTotals, add_amount,
    build_balance_rows, build_trial_balances, consolidate_account_assets, require_asset_precision,
};
use crate::{AssetId, EntrySide, JournalGroup};
use chrono::{DateTime, Utc};
use std::collections::{BTreeMap, btree_map::Entry};

pub(super) struct Accumulator {
    origin: BalanceOrigin,
    opening: BTreeMap<BalanceKey, NetBalance>,
    running: BTreeMap<BalanceKey, RunningTotals>,
    precisions: BTreeMap<AssetId, u8>,
}

impl Accumulator {
    pub(super) fn new(basis: BalanceBasis<'_>) -> Result<Self, BalanceError> {
        let origin = match basis {
            BalanceBasis::Inception => BalanceOrigin::Inception,
            BalanceBasis::Unknown => BalanceOrigin::Unknown,
            BalanceBasis::Opening(opening) => BalanceOrigin::Opening {
                reference: opening.reference().clone(),
                as_of: opening.as_of(),
            },
        };
        let mut result = Self {
            origin,
            opening: BTreeMap::new(),
            running: BTreeMap::new(),
            precisions: BTreeMap::new(),
        };
        if let BalanceBasis::Opening(opening) = basis {
            for entry in opening.entries() {
                let key = entry.key();
                let precision = entry.net().amount().precision();
                require_asset_precision(&mut result.precisions, key.asset_id(), precision)?;
                result.opening.insert(key, entry.net());
                result
                    .running
                    .insert(key, RunningTotals::zero(key.asset_id(), precision)?);
            }
        }
        Ok(result)
    }

    pub(super) fn key_count(&self) -> usize {
        self.running.len()
    }

    pub(super) fn projection_row_count(&self) -> Result<usize, BalanceError> {
        let mut previous = None;
        let mut accounts = 0usize;
        for key in self.running.keys() {
            let account_asset = (key.account_id(), key.asset_id());
            if previous != Some(account_asset) {
                accounts = accounts.checked_add(1).ok_or(BalanceError::CountOverflow)?;
                previous = Some(account_asset);
            }
        }
        self.running
            .len()
            .checked_add(accounts)
            .and_then(|rows| rows.checked_add(self.precisions.len()))
            .ok_or(BalanceError::CountOverflow)
    }

    pub(super) fn validate_cutoff(&self, as_of: DateTime<Utc>) -> Result<(), BalanceError> {
        match self.origin {
            BalanceOrigin::Opening {
                as_of: opening_as_of,
                ..
            } if as_of < opening_as_of => {
                return Err(BalanceError::QueryBeforeOpening {
                    as_of,
                    opening_as_of,
                });
            }
            BalanceOrigin::Inception | BalanceOrigin::Opening { .. } | BalanceOrigin::Unknown => {}
        }
        Ok(())
    }

    pub(super) fn after_opening(&self, at: DateTime<Utc>) -> bool {
        !matches!(self.origin, BalanceOrigin::Opening { as_of, .. } if at <= as_of)
    }

    pub(super) fn push(&mut self, group: &JournalGroup) -> Result<(), BalanceError> {
        if !self.after_opening(group.timestamp()) {
            return Ok(());
        }
        for posting in group.postings() {
            let movement = BalanceMovement {
                key: BalanceKey::new(
                    posting.account_id(),
                    posting.asset_id(),
                    posting.connection_id(),
                ),
                side: posting.side(),
                amount: posting.amount(),
            };
            self.push_movement(&movement)?;
        }
        Ok(())
    }

    pub(super) fn push_movement(&mut self, movement: &BalanceMovement) -> Result<(), BalanceError> {
        let asset_id = movement.key.asset_id();
        let amount = movement.amount;
        let totals = match self.running.entry(movement.key) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                entry.insert(RunningTotals::zero(asset_id, amount.precision())?)
            }
        };
        require_asset_precision(&mut self.precisions, asset_id, amount.precision())?;
        let (total, operation) = match movement.side {
            EntrySide::Debit => (&mut totals.debits, BalanceArithmetic::MovementDebit),
            EntrySide::Credit => (&mut totals.credits, BalanceArithmetic::MovementCredit),
        };
        add_amount(total, amount, asset_id, operation)
    }

    pub(super) fn project(
        &self,
        as_of: DateTime<Utc>,
        coverage: JournalCoverage,
    ) -> Result<BalanceProjection, BalanceError> {
        self.validate_cutoff(as_of)?;
        let known = !matches!(self.origin, BalanceOrigin::Unknown);
        let balances = build_balance_rows(&self.running, &self.opening, &self.precisions, known)?;
        let account_assets = consolidate_account_assets(&balances)?;
        let trial_balances = build_trial_balances(&account_assets)?;
        let status = match coverage {
            JournalCoverage::Partial => BalanceStatus::Incomplete,
            JournalCoverage::Complete if known => BalanceStatus::Complete,
            JournalCoverage::Complete | JournalCoverage::Unknown => BalanceStatus::Unknown,
        };
        Ok(BalanceProjection {
            as_of,
            origin: self.origin.clone(),
            coverage,
            status,
            balances,
            account_assets,
            trial_balances,
        })
    }
}
