#![doc = r" Applying one matching rule to one day's disposals against held acquisition days."]

use clams_ledger::Amount;

use super::entry::{Entry, Selected};
use super::{DisposalTreatment, GainsLedger, LedgerError, MatchedBy};
use crate::realized_gains::{DisposalLeg, Proceeds, ProceedsValue, SignedAmount};
use crate::{Basis, FeePolicy, MatchingRule};

mod split;

impl GainsLedger {
    #[doc = r" Matches the disposals of the day at `position` against the held acquisition days the"]
    #[doc = r" rule reaches, earliest day first. The day's disposals are one disposal and each"]
    #[doc = r" acquisition day one averaged acquisition, so every disposal's matched cost is its pro-rata"]
    #[doc = r" share of the matched acquisitions' cost."]
    pub(super) fn apply_rule(&mut self, rule: usize, position: usize) -> Result<(), LedgerError> {
        let Some(matching) = self.policy.matching().get(rule).copied() else {
            return Ok(());
        };
        let Some(day) = self.buffer.get(position).map(|bucket| bucket.index) else {
            return Ok(());
        };
        let (first, last) = match matching {
            MatchingRule::SameDay => (day, day),
            MatchingRule::DaysAfter(days) => {
                (day.saturating_add(1), day.saturating_add(i64::from(days)))
            }
            MatchingRule::DaysBefore(days) => {
                (day.saturating_sub(i64::from(days)), day.saturating_sub(1))
            }
        };
        let sources: Vec<usize> = self
            .buffer
            .iter()
            .enumerate()
            .filter(|(_, bucket)| bucket.index >= first && bucket.index <= last)
            .map(|(source, _)| source)
            .collect();
        for source in sources {
            self.match_from(position, source, matching)?;
        }
        Ok(())
    }

    #[doc = r" Matches the day's total unmatched quantity against one acquisition day and splits the"]
    #[doc = r" match over the day's disposals pro rata to their unmatched quantities: the i-th takes"]
    #[doc = r" `floor(T * U_i / U) - floor(T * U_(i-1) / U)`, where `U_i` is the cumulative unmatched"]
    #[doc = r" quantity, so the shares add up to exactly the matched quantity `T`. The match is taken"]
    #[doc = r" from the acquisition day once and cut over the shares (see [`split::split`])."]
    fn match_from(
        &mut self,
        position: usize,
        source: usize,
        matching: MatchingRule,
    ) -> Result<(), LedgerError> {
        if !self.pooled() {
            return self.match_ordered(position, source, matching);
        }
        let Some(available) = self
            .buffer
            .get(source)
            .map(|bucket| bucket.acquired.totals().quantity)
        else {
            return Ok(());
        };
        if available.value().is_zero() {
            return Ok(());
        }
        let unmatched = self.unmatched_disposals(position);
        let mut total = Amount::from_msats(0);
        for (_, quantity) in &unmatched {
            total = total.checked_add(*quantity)?;
        }
        if total.value().is_zero() {
            return Ok(());
        }
        let matched = if available.value() < total.value() {
            available
        } else {
            total
        };
        let mut shares = Vec::with_capacity(unmatched.len());
        let mut cumulative = Amount::from_msats(0);
        let mut before = Amount::from_msats(0);
        for (entry, quantity) in unmatched {
            cumulative = cumulative.checked_add(quantity)?;
            let through = matched.split_proportional_floor(cumulative, total)?.0;
            shares.push((entry, through.checked_sub(before)?));
            before = through;
        }
        let Some(pool) = self
            .buffer
            .get_mut(source)
            .map(|bucket| &mut bucket.acquired)
        else {
            return Ok(());
        };
        let amounts: Vec<Amount> = shares.iter().map(|(_, share)| *share).collect();
        let pieces = split::split(pool.take(matched)?, &amounts, matched)?;
        let Some(bucket) = self.buffer.get_mut(position) else {
            return Ok(());
        };
        for ((entry, share), rows) in shares.into_iter().zip(pieces) {
            if let Some(Entry::Disposed(pending)) = bucket.entries.get_mut(entry) {
                pending.unmatched = pending.unmatched.checked_sub(share)?;
                pending
                    .selected
                    .extend(rows.into_iter().map(|selection| Selected {
                        selection: selection.into(),
                        matched_by: MatchedBy::Rule(matching),
                        adjustment: None,
                        loss_basis: None,
                        grandfathered: false,
                        portfolio: None,
                    }));
            }
        }
        Ok(())
    }

    #[doc = r" Matches each unmatched disposal in causal order against `source`'s acquisitions in the"]
    #[doc = r" lot method's order, preserving each individual acquisition lot's own cost basis."]
    fn match_ordered(
        &mut self,
        position: usize,
        source: usize,
        matching: MatchingRule,
    ) -> Result<(), LedgerError> {
        let unmatched = self.unmatched_disposals(position);
        for (entry, wanted) in unmatched {
            let Some(pool) = self
                .buffer
                .get_mut(source)
                .map(|bucket| &mut bucket.acquired)
            else {
                return Ok(());
            };
            let available = pool.totals().quantity;
            if available.value().is_zero() {
                break;
            }
            let take = if available.value() < wanted.value() {
                available
            } else {
                wanted
            };
            let selections = pool.take_with_loss_basis(take)?;
            let Some(bucket) = self.buffer.get_mut(position) else {
                return Ok(());
            };
            if let Some(Entry::Disposed(pending)) = bucket.entries.get_mut(entry) {
                pending.unmatched = pending.unmatched.checked_sub(take)?;
                pending
                    .selected
                    .extend(
                        selections
                            .into_iter()
                            .map(|(selection, loss_basis)| Selected {
                                selection: selection.into(),
                                matched_by: MatchedBy::Rule(matching),
                                adjustment: None,
                                loss_basis,
                                grandfathered: false,
                                portfolio: None,
                            }),
                    );
            }
        }
        Ok(())
    }

    fn unmatched_disposals(&self, position: usize) -> Vec<(usize, Amount)> {
        let skip_non_cession_fees = self.policy.fee_policy() == FeePolicy::NonCession;
        self.buffer
            .get(position)
            .map(|bucket| {
                bucket
                    .entries
                    .iter()
                    .enumerate()
                    .filter_map(|(entry, held)| {
                        if let Entry::Disposed(pending) = held
                            && !pending.unmatched.value().is_zero()
                            && !(skip_non_cession_fees && pending.input.leg == DisposalLeg::Fee)
                        {
                            return Some((entry, pending.unmatched));
                        }
                        None
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    #[doc = r" Under UK TCGA 1992 s.105 (`AverageCost` + `SameDay`), pools known nonnegative"]
    #[doc = r" proceeds across all taxable principal disposals of the same day pro rata by quantity,"]
    #[doc = r" conserving exact day proceeds to the minor unit."]
    pub(super) fn pool_same_day_proceeds(
        &self,
        entries: &mut std::collections::VecDeque<Entry>,
    ) -> Result<(), LedgerError> {
        if !self.policy.pools_same_day_proceeds() {
            return Ok(());
        }
        let mut indices = Vec::new();
        let mut total_qty = Amount::from_msats(0);
        let mut total_proceeds = self.scope.zero_basis();
        for (index, entry) in entries.iter().enumerate() {
            let Entry::Disposed(pending) = entry else {
                continue;
            };
            if pending.input.leg != DisposalLeg::Principal
                || pending.input.treatment != DisposalTreatment::Taxable
            {
                continue;
            }
            let ProceedsValue::Known(SignedAmount::NonNegative(amount)) =
                pending.input.proceeds.value()
            else {
                return Ok(());
            };
            total_qty = total_qty.checked_add(pending.input.disposal.quantity())?;
            total_proceeds = total_proceeds.checked_add(*amount)?;
            indices.push((index, pending.input.disposal.quantity()));
        }
        if indices.len() < 2 || total_qty.value().is_zero() {
            return Ok(());
        }
        let mut cumulative = Amount::from_msats(0);
        let mut allocated = self.scope.zero_basis();
        for (index, qty) in indices {
            cumulative = cumulative.checked_add(qty)?;
            let through = total_proceeds
                .split_proportional_floor(cumulative, total_qty)?
                .0;
            let share = through.checked_sub(allocated)?;
            allocated = through;
            if let Some(Entry::Disposed(pending)) = entries.get_mut(index) {
                let old = &pending.input.proceeds;
                pending.input.proceeds = Proceeds::try_new(
                    old.asset(),
                    old.precision(),
                    Basis::Known(share),
                    old.evidence().clone(),
                )?;
            }
        }
        Ok(())
    }
}
