#![doc = r" Specific identification: taking exactly the lots a user designated, or failing explicitly."]

use clams_ledger::Amount;

use super::deferral::Deferred;
use super::entry::Pending;
use super::{DesignationProblem, GainsLedger, LedgerError};
use crate::pool::Pool;
use crate::realized_gains::DisposalLeg;
use crate::{CustodyId, EventId, EventKey, LotSelection, OpenLot};

impl GainsLedger {
    #[doc = r" Checks every designated lot before taking any, so a rejection changes nothing. A"]
    #[doc = r" designated acquisition is taken from its open lots in acquisition-key order."]
    pub(super) fn take_designated(
        &mut self,
        pending: &Pending,
        location: Option<CustodyId>,
        lots: &[(EventId, Amount)],
    ) -> Result<Vec<(LotSelection, Option<Amount>)>, LedgerError> {
        let reject = |problem| LedgerError::Designation {
            disposal: pending.input.disposal.key().id().as_str().to_owned(),
            leg: leg_name(pending.input.leg),
            problem,
        };
        let mut designated = Amount::from_msats(0);
        let mut ordered = Vec::with_capacity(lots.len());
        for (id, quantity) in lots {
            let parts: Vec<&OpenLot> = self
                .pools
                .get(&location)
                .map(|pool| parts(&self.deferred, pool, id).collect())
                .unwrap_or_default();
            if parts.is_empty() {
                return Err(reject(self.missing(id)));
            }
            let (takes, remaining) = allocate(&parts, *quantity)?;
            if remaining.value() < quantity.value() {
                return Err(reject(DesignationProblem::Excess {
                    lot: id.as_str().to_owned(),
                    designated: *quantity,
                    remaining,
                }));
            }
            ordered.extend(takes);
            designated = designated.checked_add(*quantity)?;
        }
        if designated != pending.unmatched {
            return Err(reject(DesignationProblem::Total {
                designated,
                disposed: pending.unmatched,
            }));
        }
        let pool = self.pool_mut(location);
        ordered
            .into_iter()
            .map(|(key, quantity)| Ok(pool.take_from_with_loss_basis(&key, quantity)?))
            .collect()
    }

    fn missing(&self, id: &EventId) -> DesignationProblem {
        if self
            .pools
            .values()
            .any(|pool| parts(&self.deferred, pool, id).next().is_some())
        {
            DesignationProblem::OtherCustody(id.as_str().to_owned())
        } else {
            DesignationProblem::UnknownLot(id.as_str().to_owned())
        }
    }
}

#[doc = r" The open lots of `pool` that a designation of acquisition `id` names, in key order: the"]
#[doc = r" acquisition's own lot, then the loss-deferral pieces split from it in the order they were"]
#[doc = r" split. A piece's internal identity names no acquisition."]
pub(super) fn parts<'a>(
    deferred: &'a Deferred,
    pool: &'a Pool,
    id: &'a EventId,
) -> impl Iterator<Item = &'a OpenLot> {
    pool.lots()
        .filter(move |lot| deferred.identity(lot.acquisition().key().id()) == id)
}

#[doc = r" Takes `quantity` from `parts` in order. Returns the takes and the quantity the parts"]
#[doc = r" hold; the takes fall short exactly when that quantity is less than `quantity`. The parts of"]
#[doc = r" distinct designated acquisitions are distinct lots, so no earlier take reduces them."]
pub(super) fn allocate(
    parts: &[&OpenLot],
    quantity: Amount,
) -> Result<(Vec<(EventKey, Amount)>, Amount), LedgerError> {
    let mut wanted = quantity;
    let mut remaining = Amount::from_msats(0);
    let mut takes = Vec::with_capacity(parts.len());
    for lot in parts {
        let key = lot.acquisition().key();
        let open = lot.remaining_quantity();
        remaining = remaining.checked_add(open)?;
        let take = if open.value() < wanted.value() {
            open
        } else {
            wanted
        };
        if !take.value().is_zero() {
            wanted = wanted.checked_sub(take)?;
            takes.push((key.clone(), take));
        }
    }
    Ok((takes, remaining))
}

#[doc = r" Stable lowercase leg name used in messages and designations."]
pub(super) const fn leg_name(leg: DisposalLeg) -> &'static str {
    match leg {
        DisposalLeg::Principal => "principal",
        DisposalLeg::Fee => "fee",
    }
}
