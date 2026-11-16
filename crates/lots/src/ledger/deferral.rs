#![doc = r" Loss deferral: disallowing a loss on replaced units and carrying it into the replacements."]

mod average;
mod pieces;

pub(super) use pieces::Deferred;

use std::collections::VecDeque;

use clams_ledger::{Amount, DateTime, Utc};

use super::entry::Entry;
use super::holdings::Holder;
use super::{GainsLedger, LedgerError, SettledDisposal};
use crate::realized_gains::{DisposalGains, SignedGain};
use crate::{Acquisition, Disposal, EventKey, LossDeferral, OpenLot, ReplacementHeld};

#[doc = r" Where a replacement candidate is: an open lot, or a held acquisition of a later event."]
#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    Open { holder: Holder, key: EventKey },
    Rest(usize),
    Later(usize, usize),
}

#[doc = r" One replacement candidate and the units it can still replace."]
#[derive(Debug)]
struct Candidate {
    source: Source,
    quantity: Amount,
}

#[doc = r" A loss row's disallowed amount for some of its units, or unknown when its gain is."]
#[derive(Debug, Clone, Copy)]
enum Disallowed {
    Known(Amount),
    Unknown,
}

#[doc = r" Units of one row replaced by units of one candidate."]
#[derive(Debug)]
struct Pairing {
    candidate: usize,
    row: usize,
    quantity: Amount,
    disallowed: Disallowed,
}

#[doc = r" A row whose loss, known or not, its replaced units may disallow."]
struct LossRow {
    row: usize,
    quantity: Amount,
    loss: Option<Amount>,
}

impl GainsLedger {
    #[doc = r" Disallows the settled disposal's losses on replaced units, earliest replacements first."]
    pub(super) fn defer(
        &mut self,
        settled: &mut SettledDisposal,
        rest: &mut VecDeque<Entry>,
    ) -> Result<(), LedgerError> {
        let Some(deferral) = self.policy.deferral() else {
            return Ok(());
        };
        let rows = loss_rows(&settled.gains);
        if rows.is_empty() {
            return Ok(());
        }
        let disposal = settled.gains.disposal().clone();
        let day = self.policy.day(disposal.key().at());
        let mut limit = sum(rows.iter().map(|row| row.quantity))?;
        let candidates = self.candidates(&disposal, day, deferral, rest, limit)?;
        limit = smaller(
            limit,
            sum(candidates.iter().map(|candidate| candidate.quantity))?,
        );
        if deferral.held() == ReplacementHeld::WindowEnd {
            let end = day.saturating_add(i64::from(deferral.days_after()));
            limit = smaller(limit, self.holdings_through(end, rest)?);
        }
        let pairings = pair(&rows, &candidates, limit)?;
        for pairing in &pairings {
            if let Disallowed::Known(amount) = pairing.disallowed
                && let Some(terms) = settled.rows.get_mut(pairing.row)
            {
                terms.disallowed_loss = Some(match terms.disallowed_loss {
                    Some(previous) => previous.checked_add(amount)?,
                    None => amount,
                });
            }
        }
        self.replace(&settled.gains, &candidates, &pairings, rest)
    }

    #[doc = r" Replacement candidates in pairing order, up to the first whose units reach `need`:"]
    #[doc = r" pairing never takes units past that many, so later candidates are never read."]
    fn candidates(
        &self,
        disposal: &Disposal,
        day: i64,
        deferral: LossDeferral,
        rest: &VecDeque<Entry>,
        need: Amount,
    ) -> Result<Vec<Candidate>, LedgerError> {
        let last = day.saturating_add(i64::from(deferral.days_after()));
        let mut candidates = self.open_candidates(disposal, day, deferral, need)?;
        let mut total = sum(candidates.iter().map(|candidate| candidate.quantity))?;
        let held = rest
            .iter()
            .enumerate()
            .map(|(index, entry)| (Source::Rest(index), entry));
        let later = self
            .buffer
            .iter()
            .enumerate()
            .take_while(|(_, bucket)| bucket.index <= last)
            .flat_map(|(position, bucket)| {
                bucket
                    .entries
                    .iter()
                    .enumerate()
                    .map(move |(index, entry)| (Source::Later(position, index), entry))
            });
        for (source, entry) in held.chain(later) {
            if total.value() >= need.value() {
                break;
            }
            if let Entry::Acquired(acquisition) = entry
                && self.eligible(disposal, acquisition)
            {
                total = total.checked_add(acquisition.quantity())?;
                candidates.push(Candidate {
                    source,
                    quantity: acquisition.quantity(),
                });
            }
        }
        Ok(candidates)
    }

    #[doc = r" Whether units of `acquisition` may replace the disposal's: not its own journal's, and"]
    #[doc = r" not already a replacement."]
    fn eligible(&self, disposal: &Disposal, acquisition: &Acquisition) -> bool {
        acquisition.evidence() != disposal.evidence()
            && !self.deferred.is_replacement(acquisition.key().id())
    }

    #[doc = r" Open lots, held or in transit, acquired in the window before the disposal and since the"]
    #[doc = r" policy took effect, in acquisition-key then holder order, up to the first whose units"]
    #[doc = r" reach `need`. Each location contributes its lots in key order until they reach `need`."]
    fn open_candidates(
        &self,
        disposal: &Disposal,
        day: i64,
        deferral: LossDeferral,
        need: Amount,
    ) -> Result<Vec<Candidate>, LedgerError> {
        let first = day.saturating_sub(i64::from(deferral.days_before()));
        let from = window_floor(disposal.key(), deferral);
        let replaces = |lot: &&OpenLot| {
            let acquisition = lot.acquisition();
            self.policy.day(acquisition.key().at()) >= first
                && self
                    .since
                    .is_none_or(|since| acquisition.key().at() >= since)
                && self.eligible(disposal, acquisition)
        };
        let mut open: Vec<(EventKey, Holder, Amount)> = Vec::new();
        for (location, pool) in &self.pools {
            let mut reached = Amount::from_msats(0);
            for lot in pool
                .lots_from(from.as_ref())
                .take_while(|lot| lot.acquisition().key() < disposal.key())
                .filter(replaces)
            {
                if reached.value() >= need.value() {
                    break;
                }
                reached = reached.checked_add(lot.remaining_quantity())?;
                open.push(entry(Holder::Location(location.clone()), lot));
            }
        }
        for (transfer, lots) in &self.transit {
            for lot in lots
                .iter()
                .filter(|lot| lot.acquisition().key() < disposal.key())
                .filter(replaces)
            {
                open.push(entry(Holder::Transit(transfer.clone()), lot));
            }
        }
        open.sort_by(|left, right| (&left.0, &left.1).cmp(&(&right.0, &right.1)));
        let mut reached = Amount::from_msats(0);
        let mut candidates = Vec::new();
        for (key, holder, quantity) in open {
            if reached.value() >= need.value() {
                break;
            }
            reached = reached.checked_add(quantity)?;
            candidates.push(Candidate {
                source: Source::Open { holder, key },
                quantity,
            });
        }
        Ok(candidates)
    }

    #[doc = r" Total holdings once every held event through calendar day `end` has settled."]
    fn holdings_through(&self, end: i64, rest: &VecDeque<Entry>) -> Result<Amount, LedgerError> {
        let mut total = self.holdings()?;
        let later = self
            .buffer
            .iter()
            .take_while(|bucket| bucket.index <= end)
            .flat_map(|bucket| bucket.entries.iter());
        for entry in rest.iter().chain(later) {
            let (added, removed) = entry.holdings_change();
            total = total.checked_add(added)?;
            total = if total.value() < removed.value() {
                Amount::from_msats(0)
            } else {
                total.checked_sub(removed)?
            };
        }
        Ok(total)
    }
}

#[doc = r" A key no later than any acquisition on the window's first calendar day in any time zone:"]
#[doc = r" two days more than `days_before` before the disposal, or none when that is out of range."]
fn window_floor(disposal: &EventKey, deferral: LossDeferral) -> Option<EventKey> {
    let days = i64::from(deferral.days_before()).checked_add(2)?;
    let seconds = disposal
        .at()
        .timestamp()
        .checked_sub(days.checked_mul(86_400)?)?;
    let at = DateTime::<Utc>::from_timestamp(seconds, 0)?;
    Some(EventKey::new(at, disposal.id().clone()))
}

fn entry(holder: Holder, lot: &OpenLot) -> (EventKey, Holder, Amount) {
    (
        lot.acquisition().key().clone(),
        holder,
        lot.remaining_quantity(),
    )
}

fn loss_rows(gains: &DisposalGains) -> Vec<LossRow> {
    gains
        .rows()
        .iter()
        .enumerate()
        .filter_map(|(row, gain)| {
            let quantity = gain.selection().quantity;
            match gain.gain() {
                Some(SignedGain::Gain(_)) => None,
                Some(SignedGain::Loss(loss)) => Some(LossRow {
                    row,
                    quantity,
                    loss: Some(loss),
                }),
                None => Some(LossRow {
                    row,
                    quantity,
                    loss: None,
                }),
            }
        })
        .collect()
}

fn sum(mut values: impl Iterator<Item = Amount>) -> Result<Amount, LedgerError> {
    values.try_fold(Amount::from_msats(0), |total, value| {
        Ok(total.checked_add(value)?)
    })
}

pub(super) fn smaller(left: Amount, right: Amount) -> Amount {
    if right.value() < left.value() {
        right
    } else {
        left
    }
}

#[doc = r" Pairs loss rows with candidates in order, up to `limit` units in all. Each row's disallowed"]
#[doc = r" amounts are cumulative floors of its loss, so a fully replaced row disallows all of it."]
fn pair(
    rows: &[LossRow],
    candidates: &[Candidate],
    mut limit: Amount,
) -> Result<Vec<Pairing>, LedgerError> {
    let mut pairings = Vec::new();
    let mut left: Vec<Amount> = candidates
        .iter()
        .map(|candidate| candidate.quantity)
        .collect();
    let mut candidate = 0_usize;
    for row in rows {
        let mut paired = Amount::from_msats(0);
        let mut disallowed_before = None::<Amount>;
        while !limit.value().is_zero() && paired.value() < row.quantity.value() {
            let Some(available) = left.get_mut(candidate) else {
                return Ok(pairings);
            };
            if available.value().is_zero() {
                candidate = candidate.saturating_add(1);
                continue;
            }
            let quantity = smaller(
                smaller(row.quantity.checked_sub(paired)?, *available),
                limit,
            );
            *available = available.checked_sub(quantity)?;
            limit = limit.checked_sub(quantity)?;
            paired = paired.checked_add(quantity)?;
            let disallowed = match row.loss {
                Some(loss) => {
                    let (through, _) = loss.split_proportional_floor(paired, row.quantity)?;
                    let before = disallowed_before.unwrap_or(Amount::zero(loss.precision())?);
                    disallowed_before = Some(through);
                    Disallowed::Known(through.checked_sub(before)?)
                }
                None => Disallowed::Unknown,
            };
            pairings.push(Pairing {
                candidate,
                row: row.row,
                quantity,
                disallowed,
            });
        }
    }
    Ok(pairings)
}
