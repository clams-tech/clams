#![doc = r" Allocating the pool's open lots to custodies at a cutover from pool scope to custody scope."]
#![doc = r""]
#![doc = r" The user's custody allocations apply first, in order, each up to what its lot has open and"]
#![doc = r" its custody holds. Then the custodies and transfers are filled in order of their earliest"]
#![doc = r" still-held unit, each up to its balance at the cutover, from the open lots walked in the new"]
#![doc = r" policy's selection order (tax-optimized walks highest unit cost first). An allocation that"]
#![doc = r" names more than its lot has open or its custody holds applies what it can and raises an issue;"]
#![doc = r" the rule fills the rest, so every custody is filled exactly."]

use clams_ledger::{Amount, DateTime, Utc};

use super::holders::Target;
use crate::ledger::deferral::smaller;
use crate::ledger::designated::{allocate, parts};
use crate::ledger::holdings::{Holder, part};
use crate::ledger::{CutoverIssue, CutoverProblem, GainsLedger, LedgerError};
use crate::pool::Pool;
use crate::{CustodyAllocation, OpenLot};

impl GainsLedger {
    pub(super) fn allocate(
        &mut self,
        lots: Vec<(Holder, OpenLot)>,
        at: DateTime<Utc>,
        allocations: &[CustodyAllocation],
    ) -> Result<Vec<(Holder, OpenLot)>, LedgerError> {
        let holders = self.holders.take().ok_or(LedgerError::CutoverInventory)?;
        let mut open = Pool::new(self.policy.order(), self.scope.zero_basis(), usize::MAX);
        for (_, lot) in lots {
            open.receive(lot)?;
        }
        let mut targets = holders.targets()?;
        let mut allocated = Vec::new();
        for allocation in allocations {
            allocated.extend(self.designate(&mut open, &mut targets, at, allocation)?);
        }
        for target in targets {
            if open.totals().quantity.value() < target.quantity.value() {
                return Err(LedgerError::CutoverInventory);
            }
            for selection in open.take(target.quantity)? {
                allocated.push((target.holder.clone(), part(selection)?));
            }
        }
        if !open.totals().quantity.value().is_zero() {
            return Err(LedgerError::CutoverInventory);
        }
        Ok(allocated)
    }

    #[doc = r" Applies one custody allocation, reducing its custody's remaining balance."]
    fn designate(
        &mut self,
        open: &mut Pool,
        targets: &mut [Target],
        at: DateTime<Utc>,
        allocation: &CustodyAllocation,
    ) -> Result<Vec<(Holder, OpenLot)>, LedgerError> {
        let holder = Holder::Location(Some(allocation.custody().clone()));
        let target = targets.iter_mut().find(|target| target.holder == holder);
        let room = target
            .as_ref()
            .map_or(Amount::from_msats(0), |target| target.quantity);
        let lots: Vec<&OpenLot> = parts(&self.deferred, open, allocation.lot()).collect();
        let (plan, _) = allocate(&lots, smaller(allocation.quantity(), room))?;
        let mut applied = Amount::from_msats(0);
        let mut taken = Vec::with_capacity(plan.len());
        for (key, quantity) in plan {
            taken.push((holder.clone(), part(open.take_from(&key, quantity)?)?));
            applied = applied.checked_add(quantity)?;
        }
        if let Some(target) = target {
            target.quantity = target.quantity.checked_sub(applied)?;
        }
        if applied != allocation.quantity() {
            self.cutover_issues.push(CutoverIssue {
                at,
                problem: CutoverProblem::Allocation {
                    custody: allocation.custody().as_str().to_owned(),
                    lot: allocation.lot().as_str().to_owned(),
                    designated: allocation.quantity(),
                    applied,
                },
            });
        }
        Ok(taken)
    }
}
