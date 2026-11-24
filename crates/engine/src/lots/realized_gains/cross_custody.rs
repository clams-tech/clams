#![doc = "Collects and allocates orphan-custody Bitcoin fees across a multi-custody payment journal."]

use std::collections::{BTreeMap, BTreeSet};

use clams_ledger::Amount;
use clams_lots::{Disposed, EventKey, EvidenceRef, FoldEvent, Leg};

use super::build::Stream;
use super::types::RealizedGainsError;
use super::valuation::{AttachedExpense, Valuation};
use crate::lots::folded::FoldRun;

#[doc = r" Orphan-custody fee legs of multi-custody payment journals within one folded page."]
#[doc = r""]
#[doc = r" When a payment spends multiple custodies and one custody contributes only fees (`principal == 0`),"]
#[doc = r" its fee leg has a distinct `EventKey` from the principal legs. Its value still attaches to the"]
#[doc = r" journal's principal legs pro rata by quantity rather than becoming an unattached `fee_cost`."]
#[derive(Default)]
pub(super) struct CrossCustodyFees {
    pub(super) shares: BTreeMap<EventKey, AttachedExpense>,
    pub(super) attached: BTreeSet<EventKey>,
}

impl Stream<'_, '_> {
    pub(super) fn cross_custody_fees(
        &mut self,
        page: &[FoldEvent],
        run: &FoldRun<'_, '_>,
    ) -> Result<CrossCustodyFees, RealizedGainsError> {
        let mut principals: BTreeMap<EvidenceRef, Vec<(EventKey, Amount)>> = BTreeMap::new();
        let mut principal_keys: BTreeSet<EventKey> = BTreeSet::new();
        let mut orphan_fees: BTreeMap<EvidenceRef, Vec<&Disposed>> = BTreeMap::new();
        for event in page {
            let FoldEvent::Disposed(disposed) = event else {
                continue;
            };
            let disposal = &disposed.outcome.disposal;
            if disposed.leg == Leg::Principal {
                principal_keys.insert(disposal.key().clone());
                principals
                    .entry(disposal.evidence().clone())
                    .or_default()
                    .push((disposal.key().clone(), disposal.quantity()));
            }
        }
        for event in page {
            let FoldEvent::Disposed(disposed) = event else {
                continue;
            };
            let disposal = &disposed.outcome.disposal;
            if disposed.leg == Leg::Fee
                && !principal_keys.contains(disposal.key())
                && principals.contains_key(disposal.evidence())
            {
                orphan_fees
                    .entry(disposal.evidence().clone())
                    .or_default()
                    .push(disposed);
            }
        }
        let mut cross = CrossCustodyFees::default();
        for (evidence, fees) in orphan_fees {
            let Some(targets) = principals.get(&evidence) else {
                continue;
            };
            let Some(first) = fees.first() else {
                continue;
            };
            let at = first.outcome.disposal.recognized_at();
            let policy = self.schedule.at(first.outcome.disposal.key().at());
            if !self.range.contains(at) && !policy.costs_depend_on_proceeds() {
                continue;
            }
            if matches!(policy.fee_policy(), clams_lots::FeePolicy::NonCession)
                && !matches!(
                    policy.method(),
                    clams_lots::CostMethod::PortfolioProportional
                )
            {
                continue;
            }
            let mut total: Option<AttachedExpense> = None;
            for fee in fees {
                cross.attached.insert(fee.outcome.disposal.key().clone());
                let valued = self.value(fee, run)?;
                let expense = AttachedExpense::from_proceeds(&valued.proceeds);
                total = match total {
                    Some(existing) => Some(existing.combine(expense)?),
                    None => Some(expense),
                };
            }
            if let Some(expense) = total {
                allocate_attached(&mut cross.shares, targets, expense)?;
            }
        }
        Ok(cross)
    }
}

pub(super) fn attached_expense(
    same_key: Option<&Valuation>,
    cross_custody: Option<&AttachedExpense>,
) -> Result<Option<AttachedExpense>, RealizedGainsError> {
    match (same_key, cross_custody) {
        (Some(fee), Some(extra)) => Ok(Some(
            AttachedExpense::from_proceeds(&fee.proceeds).combine(extra.clone())?,
        )),
        (Some(fee), None) => Ok(Some(AttachedExpense::from_proceeds(&fee.proceeds))),
        (None, Some(extra)) => Ok(Some(extra.clone())),
        (None, None) => Ok(None),
    }
}

fn allocate_attached(
    shares: &mut BTreeMap<EventKey, AttachedExpense>,
    targets: &[(EventKey, Amount)],
    expense: AttachedExpense,
) -> Result<(), RealizedGainsError> {
    match expense {
        AttachedExpense::Unknown(reference) => {
            for (key, _) in targets {
                shares.insert(key.clone(), AttachedExpense::Unknown(reference.clone()));
            }
        }
        AttachedExpense::Known(mut remaining) => {
            let mut quantity_left = targets
                .iter()
                .try_fold(Amount::from_msats(0), |sum, (_, qty)| sum.checked_add(*qty))?;
            for (key, quantity) in targets {
                let (share, _) = remaining.split_proportional_floor(*quantity, quantity_left)?;
                remaining = remaining.checked_sub(share)?;
                quantity_left = quantity_left.checked_sub(*quantity)?;
                shares.insert(key.clone(), AttachedExpense::Known(share));
            }
        }
    }
    Ok(())
}
