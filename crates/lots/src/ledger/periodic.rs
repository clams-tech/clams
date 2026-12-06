#![doc = r" Periodic total average: one unit cost per period over opening holdings and the period's acquisitions."]

use clams_ledger::Amount;

use super::entry::{Bucket, Entry, Selected};
use super::{GainsLedger, LedgerError, MatchedBy, SettledDisposal, Settlement};
use crate::realized_gains::{DisposalLeg, RowSelection, RowSource};
use crate::{AveragePeriod, Basis, EvidenceRef, FeePolicy};

impl GainsLedger {
    #[doc = r" Costs every disposal of the period at the period's average, rounding each cumulative"]
    #[doc = r" cost down, then carries the rest of the period's basis into the pooled position."]
    pub(super) fn settle_period(
        &mut self,
        bucket: Bucket,
        period: AveragePeriod,
        settlement: Settlement,
    ) -> Result<Vec<SettledDisposal>, LedgerError> {
        let (quantity, cost) = self.period_totals(&bucket, period)?;
        let non_cession_active = self.period_non_cession_active(&bucket)?;
        let denominator = if quantity.value() >= non_cession_active.value() {
            quantity.checked_sub(non_cession_active)?
        } else {
            Amount::from_msats(0)
        };
        let mut disposed = Amount::from_msats(0);
        let mut allocated = self.scope.zero_basis();
        let mut settled = Vec::new();
        for entry in bucket.entries {
            match entry {
                Entry::Acquired(acquisition) => self.position_mut(None).receive(&acquisition)?,
                Entry::Disposed(mut pending) => {
                    if pending.unmatched.value().is_zero() {
                        settled.push(self.settle(*pending, settlement)?);
                        continue;
                    }
                    if self.policy.fee_policy() == FeePolicy::NonCession
                        && pending.input.leg == DisposalLeg::Fee
                    {
                        settled.push(self.non_cession_fee(*pending, settlement)?);
                        continue;
                    }
                    self.take_grandfathered(&mut pending)?;
                    if !pending.unmatched.value().is_zero() {
                        let taken = pending.unmatched;
                        self.position_mut(None).take(taken)?;
                        disposed = disposed.checked_add(taken)?;
                        let share = match &cost {
                            Basis::Known(total) => {
                                let (through, _) =
                                    total.split_proportional_floor(disposed, denominator)?;
                                let share = through.checked_sub(allocated)?;
                                allocated = through;
                                Basis::Known(share)
                            }
                            unknown @ Basis::Unknown { .. } => unknown.clone(),
                        };
                        pending.unmatched = Amount::from_msats(0);
                        pending.selected.push(Selected {
                            selection: RowSelection {
                                source: RowSource::Pool,
                                quantity: taken,
                                basis: share,
                            },
                            matched_by: MatchedBy::Pool,
                            adjustment: None,
                            loss_basis: None,
                            grandfathered: false,
                            portfolio: None,
                        });
                    }
                    settled.push(self.settle(*pending, settlement)?);
                }
                Entry::Moved { .. } | Entry::Departed { .. } | Entry::Arrived { .. } => {}
            }
        }
        let remaining = match cost {
            Basis::Known(total) => Basis::Known(total.checked_sub(allocated)?),
            unknown @ Basis::Unknown { .. } => unknown,
        };
        self.position_mut(None).restate(&remaining)?;
        Ok(settled)
    }

    #[doc = r" Active-pool quantity removed by non-cession fees during this period, after any"]
    #[doc = r" grandfathered lots are consumed in chronological order."]
    fn period_non_cession_active(&self, bucket: &Bucket) -> Result<Amount, LedgerError> {
        if self.policy.fee_policy() != FeePolicy::NonCession {
            return Ok(Amount::from_msats(0));
        }
        let mut gf_left = self.grandfathered_quantity(None);
        let mut active_fees = Amount::from_msats(0);
        for entry in &bucket.entries {
            let Entry::Disposed(pending) = entry else {
                continue;
            };
            let wanted = pending.unmatched;
            let from_gf = if gf_left.value() < wanted.value() {
                gf_left
            } else {
                wanted
            };
            gf_left = gf_left.checked_sub(from_gf)?;
            let from_active = wanted.checked_sub(from_gf)?;
            if pending.input.leg == DisposalLeg::Fee {
                active_fees = active_fees.checked_add(from_active)?;
            }
        }
        Ok(active_fees)
    }

    #[doc = r" Opening plus acquired quantity, and their total basis when every part of it is known."]
    fn period_totals(
        &mut self,
        bucket: &Bucket,
        period: AveragePeriod,
    ) -> Result<(Amount, Basis), LedgerError> {
        let opening = self.position_mut(None);
        let mut quantity = opening.quantity()?;
        let mut known = opening
            .unknown_quantity()
            .value()
            .is_zero()
            .then_some(opening.known_cost());
        for entry in &bucket.entries {
            if let Entry::Acquired(acquisition) = entry {
                quantity = quantity.checked_add(acquisition.quantity())?;
                known = match (known, acquisition.basis()) {
                    (Some(total), Basis::Known(cost)) => Some(total.checked_add(*cost)?),
                    _ => None,
                };
            }
        }
        let cost = match known {
            Some(total) => Basis::Known(total),
            None => Basis::Unknown {
                reference: EvidenceRef::try_new(&format!(
                    "periodic-average-unknown:{}",
                    label(bucket.index, period)
                ))?,
            },
        };
        Ok((quantity, cost))
    }
}

fn label(index: i64, period: AveragePeriod) -> String {
    match period {
        AveragePeriod::Year => index.to_string(),
        AveragePeriod::Month => format!(
            "{}-{:02}",
            index.div_euclid(12),
            index.rem_euclid(12).saturating_add(1)
        ),
    }
}
