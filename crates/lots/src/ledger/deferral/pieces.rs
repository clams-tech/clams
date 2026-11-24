#![doc = r" Replacement pieces: the replaced units of a lot, split off with the disallowed loss added."]

use std::collections::{BTreeMap, VecDeque};

use clams_ledger::{Amount, DateTime, Offset, Utc, Zone};

use super::{Candidate, Disallowed, Pairing, Source};
use crate::ledger::entry::Entry;
use crate::ledger::holdings::Holder;
use crate::ledger::{GainsLedger, LedgerError};
use crate::pool::{selected_basis, selected_loss_basis};
use crate::realized_gains::DisposalGains;
use crate::{
    Acquisition, Basis, EventId, EventKey, EvidenceRef, HoldingPeriod, LotError, LotSelection,
    OpenLot,
};

#[doc = r" Pieces created by loss deferral and the disallowed loss each carries."]
#[derive(Debug, Clone, Default)]
pub(in crate::ledger) struct Deferred {
    pieces: u64,
    adjustments: BTreeMap<EventId, Carried>,
    #[doc = r" Each open piece and the acquisition it was split from."]
    origins: BTreeMap<EventId, EventId>,
}

#[doc = r" The disallowed loss a piece carries, its quantity when created, and how much of that quantity"]
#[doc = r" disposals have already taken."]
#[derive(Debug, Clone)]
struct Carried {
    loss: Amount,
    quantity: Amount,
    disposed: Amount,
}

#[doc = r" The disposal whose loss is disallowed and how replacements take its holding period."]
struct Context<'a> {
    gains: &'a DisposalGains,
    holding: HoldingPeriod,
    zone: Zone,
}

impl Deferred {
    #[doc = r" Allocates the disallowed loss carried by the next `taken` units disposed of from piece `id`,"]
    #[doc = r" `None` when `id` carries none. Like a lot's basis, the loss is allocated by cumulative floor:"]
    #[doc = r" `floor(L * D_after / Q) - floor(L * D_before / Q)` over the piece's disposed quantity `D`, so"]
    #[doc = r" the shares of all its units sum to exactly `L`."]
    pub(in crate::ledger) fn allocate(
        &mut self,
        id: &EventId,
        taken: Amount,
    ) -> Result<Option<Amount>, LedgerError> {
        let Some(carried) = self.adjustments.get_mut(id) else {
            return Ok(None);
        };
        let through = carried.disposed.checked_add(taken)?;
        let through = if through.value() > carried.quantity.value() {
            carried.quantity
        } else {
            through
        };
        let (before, _) = carried
            .loss
            .split_proportional_floor(carried.disposed, carried.quantity)?;
        let (after, _) = carried
            .loss
            .split_proportional_floor(through, carried.quantity)?;
        carried.disposed = through;
        Ok(Some(after.checked_sub(before)?))
    }

    #[doc = r" Whether units already replaced a loss and so cannot replace another."]
    pub(in crate::ledger) fn is_replacement(&self, id: &EventId) -> bool {
        self.origins.contains_key(id)
    }

    #[doc = r" The acquisition identity a lot answers to in designations: its piece's origin, or its own."]
    pub(in crate::ledger) fn identity<'a>(&'a self, id: &'a EventId) -> &'a EventId {
        self.origins.get(id).unwrap_or(id)
    }

    #[doc = r" Number of open pieces whose replacement facts are kept."]
    pub(in crate::ledger) fn len(&self) -> usize {
        self.origins.len()
    }

    #[doc = r" Forgets a piece once none of its units remain open anywhere."]
    pub(in crate::ledger) fn release(&mut self, id: &EventId) {
        self.adjustments.remove(id);
        self.origins.remove(id);
    }

    fn piece(
        &mut self,
        original: &Acquisition,
        quantity: Amount,
        own: Basis,
        loss_basis: Option<Amount>,
        pairing: &Pairing,
        context: &Context<'_>,
    ) -> Result<Acquisition, LedgerError> {
        self.pieces = self
            .pieces
            .checked_add(1)
            .ok_or(LotError::InvalidReference)?;
        let id = EventId::try_new(&format!(
            "{}~{:020}",
            original.key().id().as_str(),
            self.pieces
        ))?;
        let disposal = context.gains.disposal();
        let basis = match (own, pairing.disallowed) {
            (Basis::Known(own), Disallowed::Known(adjustment)) => {
                self.adjustments.insert(
                    id.clone(),
                    Carried {
                        loss: adjustment,
                        quantity,
                        disposed: Amount::from_msats(0),
                    },
                );
                Basis::Known(own.checked_add(adjustment)?)
            }
            (Basis::Known(_), Disallowed::Unknown) => Basis::Unknown {
                reference: EvidenceRef::try_new(&format!(
                    "loss-deferral-unknown:{}",
                    disposal.key().id().as_str()
                ))?,
            },
            (unknown @ Basis::Unknown { .. }, _) => unknown,
        };
        self.origins.insert(id.clone(), original.key().id().clone());
        let piece = original
            .with_id(id)
            .with_quantity_basis_and_loss_basis(quantity, basis, loss_basis)?;
        if context.holding == HoldingPeriod::Own {
            return Ok(piece);
        }
        let replaced_at = context
            .gains
            .rows()
            .get(pairing.row)
            .and_then(|row| row.selection().source.acquisition())
            .map_or(disposal.recognized_at(), Acquisition::holding_period_start);
        let disposed_at = disposal.recognized_at();
        let held_days = local_day(disposed_at, context.zone)
            .saturating_sub(local_day(replaced_at, context.zone));
        let inherited = if held_days <= 0 {
            Some(original.holding_period_start())
        } else {
            shift_local_days(original.holding_period_start(), held_days, context.zone)
        };
        Ok(piece.with_holding_period_start(inherited.ok_or(LotError::InvalidRecognitionTime)?)?)
    }
}

fn local_day(at: DateTime<Utc>, zone: Zone) -> i64 {
    i64::from(at.with_timezone(&zone).date_naive().to_epoch_days())
}

fn shift_local_days(at: DateTime<Utc>, days: i64, zone: Zone) -> Option<DateTime<Utc>> {
    let original_offset = at.with_timezone(&zone).offset().fix().local_minus_utc();
    let naive_seconds = at.timestamp().checked_sub(days.checked_mul(86_400)?)?;
    let nanos = at.timestamp_subsec_nanos();
    let shifted = DateTime::<Utc>::from_timestamp(naive_seconds, nanos)?;
    let shifted_offset = shifted
        .with_timezone(&zone)
        .offset()
        .fix()
        .local_minus_utc();
    let offset_delta = i64::from(original_offset).checked_sub(i64::from(shifted_offset))?;
    DateTime::<Utc>::from_timestamp(naive_seconds.checked_add(offset_delta)?, nanos)
}

impl GainsLedger {
    #[doc = r" Splits each paired candidate into its replacing pieces, later candidates first so"]
    #[doc = r" earlier held positions stay valid."]
    pub(super) fn replace(
        &mut self,
        gains: &DisposalGains,
        candidates: &[Candidate],
        pairings: &[Pairing],
        rest: &mut VecDeque<Entry>,
    ) -> Result<(), LedgerError> {
        let holding = self
            .policy
            .deferral()
            .map_or(HoldingPeriod::Own, |deferral| deferral.holding_period());
        let context = Context {
            gains,
            holding,
            zone: self.policy.time_zone(),
        };
        for (index, candidate) in candidates.iter().enumerate().rev() {
            let group: Vec<&Pairing> = pairings
                .iter()
                .filter(|pairing| pairing.candidate == index)
                .collect();
            if group.is_empty() {
                continue;
            }
            match &candidate.source {
                Source::Open {
                    holder: Holder::Location(location),
                    key,
                } => {
                    let pool = self
                        .pools
                        .get_mut(location)
                        .ok_or(LotError::InsufficientInventory)?;
                    for pairing in group {
                        let (taken, loss_basis) =
                            pool.take_from_with_loss_basis(key, pairing.quantity)?;
                        let piece = self.deferred.piece(
                            &taken.acquisition,
                            pairing.quantity,
                            taken.basis,
                            loss_basis,
                            pairing,
                            &context,
                        )?;
                        pool.add(OpenLot::try_new(piece, pairing.quantity)?)?;
                    }
                }
                Source::Open {
                    holder: Holder::Transit(transfer),
                    key,
                } => {
                    let lots = self
                        .transit
                        .get_mut(transfer)
                        .ok_or(LotError::InsufficientInventory)?;
                    for pairing in group {
                        let (taken, loss_basis) = take_in_transit(lots, key, pairing.quantity)?;
                        let piece = self.deferred.piece(
                            &taken.acquisition,
                            pairing.quantity,
                            taken.basis,
                            loss_basis,
                            pairing,
                            &context,
                        )?;
                        lots.push(OpenLot::try_new(piece, pairing.quantity)?);
                    }
                }
                Source::Rest(entry) => {
                    split_held(rest, *entry, &group, &mut self.deferred, &context)?;
                }
                Source::Later(position, entry) => {
                    let bucket = self
                        .buffer
                        .get_mut(*position)
                        .ok_or(LotError::InsufficientInventory)?;
                    split_held(
                        &mut bucket.entries,
                        *entry,
                        &group,
                        &mut self.deferred,
                        &context,
                    )?;
                }
            }
        }
        Ok(())
    }
}

#[doc = r" Takes `quantity` of the in-transit lot with `key` under its cumulative floor allocation,"]
#[doc = r" so the arriving custody receives the rest and the pieces taken from it."]
fn take_in_transit(
    lots: &mut Vec<OpenLot>,
    key: &EventKey,
    quantity: Amount,
) -> Result<(LotSelection, Option<Amount>), LedgerError> {
    let index = lots
        .iter()
        .position(|lot| lot.acquisition().key() == key)
        .filter(|index| {
            lots.get(*index)
                .is_some_and(|lot| lot.remaining_quantity().value() >= quantity.value())
        })
        .ok_or(LotError::InsufficientInventory)?;
    let lot = lots.remove(index);
    let after = lot.remaining_quantity().checked_sub(quantity)?;
    let basis = selected_basis(&lot, quantity)?;
    let loss_basis = selected_loss_basis(&lot, quantity)?;
    let acquisition = lot.acquisition().clone();
    if !after.value().is_zero() {
        lots.insert(index, OpenLot::try_new(acquisition.clone(), after)?);
    }
    Ok((
        LotSelection {
            acquisition,
            quantity,
            basis,
        },
        loss_basis,
    ))
}

#[doc = r" Splits a held acquisition into its remainder followed by its replacing pieces."]
fn split_held(
    entries: &mut VecDeque<Entry>,
    index: usize,
    group: &[&Pairing],
    deferred: &mut Deferred,
    context: &Context<'_>,
) -> Result<(), LedgerError> {
    let Some(Entry::Acquired(original)) = entries.get(index) else {
        return Err(LotError::InsufficientInventory.into());
    };
    let original = original.clone();
    let mut quantity = original.quantity();
    let mut basis = original.basis().clone();
    let mut loss_floor = original.loss_basis();
    let mut pieces = Vec::with_capacity(group.len());
    for pairing in group {
        let own = match &basis {
            Basis::Known(total) => {
                let (share, rest) = total.split_proportional_floor(pairing.quantity, quantity)?;
                basis = Basis::Known(rest);
                Basis::Known(share)
            }
            unknown @ Basis::Unknown { .. } => unknown.clone(),
        };
        let loss_share = match loss_floor {
            Some(total) => {
                let (share, rest) = total.split_proportional_floor(pairing.quantity, quantity)?;
                loss_floor = Some(rest);
                Some(share)
            }
            None => None,
        };
        quantity = quantity.checked_sub(pairing.quantity)?;
        pieces.push(Entry::Acquired(deferred.piece(
            &original,
            pairing.quantity,
            own,
            loss_share,
            pairing,
            context,
        )?));
    }
    let mut at = index;
    if quantity.value().is_zero() {
        entries.remove(index);
    } else {
        if let Some(entry) = entries.get_mut(index) {
            *entry = Entry::Acquired(
                original.with_quantity_basis_and_loss_basis(quantity, basis, loss_floor)?,
            );
        }
        at = index.saturating_add(1);
    }
    for (offset, piece) in pieces.into_iter().enumerate() {
        entries.insert(at.saturating_add(offset), piece);
    }
    Ok(())
}
