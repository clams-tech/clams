#![doc = r" Transfers departing, in transit and arriving, with their fees."]

use super::Inventory;
use crate::{
    Disposal, DisposalOutcome, LotError, PendingTransfer, TransferOutcome, TransferPhase,
    TransferPlan,
};
use clams_ledger::Amount;

impl Inventory {
    #[doc = r" Streams bounded active transfers in stable transfer identity order."]
    #[doc = r" Its exact remaining count is available without traversing or copying items."]
    pub fn pending_transfers(&self) -> impl ExactSizeIterator<Item = &PendingTransfer> {
        self.pending.values()
    }

    #[doc = r" Moves principal into explicit transit and consumes the departure fee atomically."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects ordering, duplicate active identities, insufficient custody,"]
    #[doc = r" arithmetic failure and pending or fee selection limits without mutation."]
    pub fn depart(&mut self, plan: TransferPlan) -> Result<TransferOutcome, LotError> {
        self.validate_event(plan.pool(), plan.departure().key())?;
        if self.pending.contains_key(plan.id()) {
            return Err(LotError::DuplicateTransfer);
        }
        if self.pending.len() >= self.limits.max_pending_transfers() {
            return Err(LotError::PendingTransferLimit);
        }
        if self.active_event_ids.contains(plan.arrival().key().id()) {
            return Err(LotError::DuplicateTransfer);
        }
        if self.ids.contains(plan.arrival().key().id()) {
            return Err(LotError::DuplicateLot);
        }
        let endpoint = plan.departure();
        let positions = if let Some(spend) = endpoint.custody_spend() {
            self.prepare_custody(spend)?
        } else {
            let debit = plan.principal().checked_add(endpoint.fee())?;
            let balance = self.custody_quantity(endpoint.custody_id());
            if balance.value() < debit.value() {
                return Err(LotError::InsufficientCustodyBalance);
            }
            vec![(endpoint.custody_id().clone(), balance.checked_sub(debit)?)]
        };
        let prepared = self.prepare_fee(&plan, TransferPhase::Departure)?;
        let fee = self.commit_fee(prepared);
        self.commit_custody(positions);
        self.cursor = Some(endpoint.key().clone());
        self.active_event_ids.insert(endpoint.key().id().clone());
        self.active_event_ids
            .insert(plan.arrival().key().id().clone());
        self.arrivals.insert(plan.arrival().key().clone());
        self.pending
            .insert(plan.id().clone(), PendingTransfer::new(plan.clone()));
        Ok(TransferOutcome {
            plan,
            endpoint: TransferPhase::Departure,
            fee,
        })
    }

    #[doc = r" Releases exactly matching principal and consumes the arrival fee atomically."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects missing or changed plans, ordering, insufficient fee custody,"]
    #[doc = r" custody bounds, selection limits and arithmetic failure without mutation."]
    pub fn arrive(&mut self, plan: TransferPlan) -> Result<TransferOutcome, LotError> {
        let pending = self
            .pending
            .get(plan.id())
            .ok_or(LotError::MissingTransfer)?;
        if pending.plan() != &plan {
            return Err(LotError::TransferMismatch);
        }
        if plan.pool() != self.scope.id() {
            return Err(LotError::PoolMismatch);
        }
        let endpoint = plan.arrival();
        if self
            .cursor
            .as_ref()
            .is_some_and(|cursor| endpoint.key() <= cursor)
            || self
                .arrivals
                .first()
                .is_some_and(|key| endpoint.key() != key)
        {
            return Err(LotError::OutOfOrder);
        }
        let balance = self
            .custody_quantity(endpoint.custody_id())
            .checked_add(plan.principal())?;
        if balance.value() < endpoint.fee().value() {
            return Err(LotError::InsufficientCustodyBalance);
        }
        let balance = balance.checked_sub(endpoint.fee())?;
        if !balance.value().is_zero()
            && !self.positions.contains_key(endpoint.custody_id())
            && self.positions.len() >= self.limits.max_custody_positions()
        {
            return Err(LotError::CustodyLimit);
        }
        let prepared = self.prepare_fee(&plan, TransferPhase::Arrival)?;
        let fee = self.commit_fee(prepared);
        self.set_custody(endpoint.custody_id().clone(), balance);
        self.cursor = Some(endpoint.key().clone());
        self.pending.remove(plan.id());
        self.active_event_ids.remove(plan.departure().key().id());
        self.active_event_ids.remove(endpoint.key().id());
        self.arrivals.remove(endpoint.key());
        Ok(TransferOutcome {
            plan,
            endpoint: TransferPhase::Arrival,
            fee,
        })
    }

    fn prepare_fee(
        &self,
        plan: &TransferPlan,
        phase: TransferPhase,
    ) -> Result<Option<(Disposal, Option<crate::pool::PreparedConsumption>)>, LotError> {
        let endpoint = match phase {
            TransferPhase::Departure => plan.departure(),
            TransferPhase::Arrival => plan.arrival(),
        };
        if endpoint.fee() == Amount::from_msats(0) {
            return Ok(None);
        }
        let disposal = Disposal::try_new(
            endpoint.key().clone(),
            plan.pool().clone(),
            plan.evidence().clone(),
            endpoint.custody_id().clone(),
            endpoint.fee(),
        )?;
        let prepared = if self.track_lots {
            Some(self.pool.prepare(endpoint.fee())?)
        } else {
            None
        };
        Ok(Some((disposal, prepared)))
    }

    pub(super) fn commit_fee(
        &mut self,
        prepared: Option<(Disposal, Option<crate::pool::PreparedConsumption>)>,
    ) -> Option<DisposalOutcome> {
        prepared.map(|(disposal, consumption)| match consumption {
            Some(mut consumption) => {
                let selections = std::mem::take(&mut consumption.selections);
                let totals = consumption.selected_totals.clone();
                self.commit_consumption(consumption);
                DisposalOutcome {
                    scope: self.scope.clone(),
                    disposal,
                    selections,
                    totals,
                }
            }
            None => DisposalOutcome {
                scope: self.scope.clone(),
                disposal,
                selections: Vec::new(),
                totals: crate::pool::empty_totals(self.scope.zero_basis()),
            },
        })
    }
}
