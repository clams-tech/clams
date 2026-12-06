#![doc = r" Held ledger events and the calendar buckets that hold them until they settle."]

use std::collections::VecDeque;

use clams_ledger::{Amount, AmountError};

use super::{LedgerDisposal, MatchedBy, PortfolioTerms};
use crate::pool::Pool;
use crate::realized_gains::RowSelection;
use crate::{Acquisition, Basis, CustodyId, TransferId};

#[doc = r" One input event, held until its bucket settles."]
#[derive(Debug, Clone)]
pub(super) enum Entry {
    Acquired(Acquisition),
    Disposed(Box<Pending>),
    Moved {
        from: CustodyId,
        to: CustodyId,
        quantity: Amount,
    },
    Departed {
        transfer: TransferId,
        from: CustodyId,
        quantity: Amount,
    },
    Arrived {
        transfer: TransferId,
        to: CustodyId,
    },
}

impl Entry {
    #[doc = r" Change in total holdings this entry makes once settled."]
    pub(super) fn holdings_change(&self) -> (Amount, Amount) {
        match self {
            Self::Acquired(acquisition) => (acquisition.quantity(), Amount::from_msats(0)),
            Self::Disposed(pending) => (Amount::from_msats(0), pending.funded),
            Self::Moved { .. } | Self::Departed { .. } | Self::Arrived { .. } => {
                (Amount::from_msats(0), Amount::from_msats(0))
            }
        }
    }
}

#[doc = r" A disposal leg with the quantity no rule has matched yet and the rows matched so far."]
#[derive(Debug, Clone)]
pub(super) struct Pending {
    pub(super) input: LedgerDisposal,
    pub(super) funded: Amount,
    pub(super) unmatched: Amount,
    pub(super) selected: Vec<Selected>,
}

#[doc = r" One selected lot or pooled quantity and what matched it."]
#[derive(Debug, Clone)]
pub(super) struct Selected {
    pub(super) selection: RowSelection,
    pub(super) matched_by: MatchedBy,
    pub(super) adjustment: Option<Amount>,
    pub(super) loss_basis: Option<Amount>,
    pub(super) grandfathered: bool,
    pub(super) portfolio: Option<PortfolioTerms>,
}

impl Selected {
    #[doc = r" Whether `next` disposes of more of this row's acquisition, held since the same time,"]
    #[doc = r" with the same kind of basis and matched the same way, so one row can report both."]
    pub(super) fn absorbs(&self, next: &Self) -> bool {
        let (Some(own), Some(other)) = (
            self.selection.source.acquisition(),
            next.selection.source.acquisition(),
        ) else {
            return false;
        };
        own.key() == other.key()
            && own.recognized_at() == other.recognized_at()
            && own.holding_period_start() == other.holding_period_start()
            && self.matched_by == next.matched_by
            && self.grandfathered == next.grandfathered
            && self.portfolio.is_none()
            && next.portfolio.is_none()
            && matches!(
                (&self.selection.basis, &next.selection.basis),
                (Basis::Known(_), Basis::Known(_)) | (Basis::Unknown { .. }, Basis::Unknown { .. })
            )
    }

    #[doc = r" Adds `next`'s quantity, cost and basis adjustment to this row; an unknown basis keeps"]
    #[doc = r" this row's evidence. Call only when [`Self::absorbs`] holds."]
    pub(super) fn absorb(&mut self, next: &Self) -> Result<(), AmountError> {
        self.selection.quantity = self
            .selection
            .quantity
            .checked_add(next.selection.quantity)?;
        if let (Basis::Known(own), Basis::Known(other)) =
            (&mut self.selection.basis, &next.selection.basis)
        {
            *own = own.checked_add(*other)?;
        }
        self.adjustment = match (self.adjustment, next.adjustment) {
            (Some(own), Some(other)) => Some(own.checked_add(other)?),
            (own, other) => own.or(other),
        };
        self.loss_basis = match (self.loss_basis, next.loss_basis) {
            (Some(own), Some(other)) => Some(own.checked_add(other)?),
            (own, other) => own.or(other),
        };
        Ok(())
    }
}

#[doc = r" The events of one calendar day or period, in causal order."]
#[derive(Debug, Clone)]
pub(super) struct Bucket {
    pub(super) index: i64,
    pub(super) entries: VecDeque<Entry>,
    #[doc = r" Number of matching rules already applied to this day's disposals."]
    pub(super) applied: usize,
    #[doc = r" Unmatched parts of this day's acquisitions, averaged as one acquisition."]
    pub(super) acquired: Pool,
}
