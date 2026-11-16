#![doc = r" Loss deferral against a pooled position: the superficial loss of an average-cost disposal."]

use std::collections::VecDeque;

use clams_ledger::Amount;

use super::smaller;
use crate::ledger::entry::Entry;
use crate::ledger::{GainsLedger, LedgerError, SettledDisposal};
use crate::realized_gains::{DisposalGains, SignedGain};
use crate::{Basis, Disposal, EvidenceRef, LossDeferral, ReplacementHeld};

impl GainsLedger {
    #[doc = r" Disallows `L * min(S, P, B) / S` of the disposal's known loss `L`, rounded down, where"]
    #[doc = r" `S` is the quantity disposed, `P` the quantity acquired in the window around it and `B`"]
    #[doc = r" the holdings at the window's end when replacements must be held then (otherwise `B`"]
    #[doc = r" does not limit). The disallowed loss joins the known cost of the disposal's pooled"]
    #[doc = r" position, not of any acquisition, and the loss row reports it. When no row has a known"]
    #[doc = r" loss but one's gain is unknown and units are replaced, an unknown amount joins that cost:"]
    #[doc = r" the units held now and those acquired later in the window take an unknown basis named"]
    #[doc = r" `loss-deferral-unknown:<disposal id>`."]
    pub(in crate::ledger) fn defer_pooled(
        &mut self,
        settled: &mut SettledDisposal,
        rest: &mut VecDeque<Entry>,
    ) -> Result<(), LedgerError> {
        let Some(deferral) = self.policy.deferral() else {
            return Ok(());
        };
        let loss = known_loss(&settled.gains);
        let unknown = settled.gains.rows().iter().any(|row| row.gain().is_none());
        if loss.is_none() && !unknown {
            return Ok(());
        }
        let disposal = settled.gains.disposal().clone();
        let disposed = disposal.quantity();
        let day = self.policy.day(disposal.key().at());
        let mut replaced = smaller(
            disposed,
            self.acquired_in_window(&disposal, day, deferral, rest)?,
        );
        if deferral.held() == ReplacementHeld::WindowEnd {
            let end = day.saturating_add(i64::from(deferral.days_after()));
            replaced = smaller(replaced, self.holdings_through(end, rest)?);
        }
        if replaced.value().is_zero() {
            return Ok(());
        }
        let Some((row, loss)) = loss else {
            let last = day.saturating_add(i64::from(deferral.days_after()));
            return self.defer_unknown(&disposal, last, rest);
        };
        let (disallowed, _) = loss.split_proportional_floor(replaced, disposed)?;
        if disallowed.value().is_zero() {
            return Ok(());
        }
        if let Some(terms) = settled.rows.get_mut(row) {
            terms.disallowed_loss = Some(disallowed);
        }
        let location = self.location(disposal.custody_id());
        self.position_mut(location).add_cost(disallowed)
    }

    #[doc = r" Restates the disposal's pooled position at an unknown basis and gives the same unknown"]
    #[doc = r" basis to each acquisition, other than by the disposal's own journal, through day `last`."]
    fn defer_unknown(
        &mut self,
        disposal: &Disposal,
        last: i64,
        rest: &mut VecDeque<Entry>,
    ) -> Result<(), LedgerError> {
        let unknown = Basis::Unknown {
            reference: EvidenceRef::try_new(&format!(
                "loss-deferral-unknown:{}",
                disposal.key().id().as_str()
            ))?,
        };
        let location = self.location(disposal.custody_id());
        let position = self.position_mut(location);
        if !position.quantity()?.value().is_zero() {
            position.restate(&unknown)?;
        }
        let later = self
            .buffer
            .iter_mut()
            .take_while(|bucket| bucket.index <= last)
            .flat_map(|bucket| bucket.entries.iter_mut());
        for entry in rest.iter_mut().chain(later) {
            if let Entry::Acquired(acquisition) = entry
                && acquisition.evidence() != disposal.evidence()
            {
                *acquisition =
                    acquisition.with_quantity_and_basis(acquisition.quantity(), unknown.clone())?;
            }
        }
        Ok(())
    }

    #[doc = r" Quantity acquired from `days_before` days before through `days_after` days after the"]
    #[doc = r" disposal's day, except by the disposal's own journal."]
    fn acquired_in_window(
        &self,
        disposal: &Disposal,
        day: i64,
        deferral: LossDeferral,
        rest: &VecDeque<Entry>,
    ) -> Result<Amount, LedgerError> {
        let first = day.saturating_sub(i64::from(deferral.days_before()));
        let last = day.saturating_add(i64::from(deferral.days_after()));
        let mut total = Amount::from_msats(0);
        for (_, evidence, quantity) in self
            .pooled
            .recent
            .iter()
            .filter(|(acquired, _, _)| *acquired >= first)
        {
            if evidence != disposal.evidence() {
                total = total.checked_add(*quantity)?;
            }
        }
        let later = self
            .buffer
            .iter()
            .take_while(|bucket| bucket.index <= last)
            .flat_map(|bucket| bucket.entries.iter());
        for entry in rest.iter().chain(later) {
            if let Entry::Acquired(acquisition) = entry
                && acquisition.evidence() != disposal.evidence()
            {
                total = total.checked_add(acquisition.quantity())?;
            }
        }
        Ok(total)
    }
}

#[doc = r" The first row with a known loss and that loss; a pooled leg has at most one known row."]
fn known_loss(gains: &DisposalGains) -> Option<(usize, Amount)> {
    gains
        .rows()
        .iter()
        .enumerate()
        .find_map(|(row, gain)| match gain.gain() {
            Some(SignedGain::Loss(loss)) => Some((row, loss)),
            Some(SignedGain::Gain(_)) | None => None,
        })
}
