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
use super::{HeldLot, ScopedLots};
use crate::ledger::deferral::smaller;
use crate::ledger::designated::{allocate, parts};
use crate::ledger::holdings::{Holder, part};
use crate::ledger::{CutoverIssue, CutoverProblem, GainsLedger, LedgerError};
use crate::pool::Pool;
use crate::{CustodyAllocation, OpenLot, SelectionPolicy};

impl GainsLedger {
    pub(super) fn allocate(
        &mut self,
        active_lots: Vec<HeldLot>,
        gf_lots: Vec<HeldLot>,
        at: DateTime<Utc>,
        allocations: &[CustodyAllocation],
    ) -> Result<ScopedLots, LedgerError> {
        let holders = self.holders.take().ok_or(LedgerError::CutoverInventory)?;
        let mut active_open = Pool::new(self.policy.order(), self.scope.zero_basis(), usize::MAX);
        for (_, lot) in active_lots {
            active_open.receive(lot)?;
        }
        let mut gf_open = Pool::new(SelectionPolicy::Fifo, self.scope.zero_basis(), usize::MAX);
        for (_, lot) in gf_lots {
            gf_open.receive(lot)?;
        }
        let mut targets = holders.targets()?;
        let mut allocated_active = Vec::new();
        let mut allocated_gf = Vec::new();
        for allocation in allocations {
            let (active, gf) =
                self.designate(&mut active_open, &mut gf_open, &mut targets, at, allocation)?;
            allocated_active.extend(active);
            allocated_gf.extend(gf);
        }
        for target in targets {
            let mut need = target.quantity;
            let gf_avail = gf_open.totals().quantity;
            let gf_take = smaller(need, gf_avail);
            if !gf_take.value().is_zero() {
                for (selection, loss_basis) in gf_open.take_with_loss_basis(gf_take)? {
                    allocated_gf.push((target.holder.clone(), part(selection, loss_basis)?));
                }
                need = need.checked_sub(gf_take)?;
            }
            if !need.value().is_zero() {
                if active_open.totals().quantity.value() < need.value() {
                    return Err(LedgerError::CutoverInventory);
                }
                for (selection, loss_basis) in active_open.take_with_loss_basis(need)? {
                    allocated_active.push((target.holder.clone(), part(selection, loss_basis)?));
                }
            }
        }
        if !active_open.totals().quantity.value().is_zero()
            || !gf_open.totals().quantity.value().is_zero()
        {
            return Err(LedgerError::CutoverInventory);
        }
        Ok((allocated_active, allocated_gf))
    }

    #[doc = r" Applies one custody allocation across grandfathered and active pools, reducing its"]
    #[doc = r" custody's remaining balance."]
    fn designate(
        &mut self,
        active_open: &mut Pool,
        gf_open: &mut Pool,
        targets: &mut [Target],
        at: DateTime<Utc>,
        allocation: &CustodyAllocation,
    ) -> Result<ScopedLots, LedgerError> {
        let holder = Holder::Location(Some(allocation.custody().clone()));
        let target = targets.iter_mut().find(|target| target.holder == holder);
        let room = target
            .as_ref()
            .map_or(Amount::from_msats(0), |target| target.quantity);
        let budget = smaller(allocation.quantity(), room);
        let (gf_taken, gf_applied) =
            self.designate_pool(gf_open, &holder, allocation.lot(), budget)?;
        let rest_budget = budget.checked_sub(gf_applied)?;
        let (active_taken, active_applied) =
            self.designate_pool(active_open, &holder, allocation.lot(), rest_budget)?;
        let applied = gf_applied.checked_add(active_applied)?;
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
        Ok((active_taken, gf_taken))
    }

    fn designate_pool(
        &self,
        open: &mut Pool,
        holder: &Holder,
        lot_id: &crate::EventId,
        budget: Amount,
    ) -> Result<(Vec<(Holder, OpenLot)>, Amount), LedgerError> {
        if budget.value().is_zero() {
            return Ok((Vec::new(), Amount::from_msats(0)));
        }
        let lots: Vec<&OpenLot> = parts(&self.deferred, open, lot_id).collect();
        let (plan, _) = allocate(&lots, budget)?;
        let mut applied = Amount::from_msats(0);
        let mut taken = Vec::with_capacity(plan.len());
        for (key, quantity) in plan {
            let (selection, loss_basis) = open.take_from_with_loss_basis(&key, quantity)?;
            taken.push((holder.clone(), part(selection, loss_basis)?));
            applied = applied.checked_add(quantity)?;
        }
        Ok((taken, applied))
    }
}
