#![doc = r" Postings fold: owned-account Bitcoin journal postings in time order become lots, transfers and disposals."]

mod apply;
mod events;
mod plan;
mod provenance;
mod spend;

pub use events::FoldEvent;
pub use provenance::{acquisition_journal_id, journal_evidence_id};

use clams_ledger::{Amount, Decimal, EntrySide, Timestamp};

use crate::realized_gains::SignedAmount;
use crate::{
    DisposalOutcome, DisposalTreatment, EvidenceRef, Inventory, LotError, PoolScope,
    SelectionPolicy, TransferOutcome, TransferPlan,
};

#[doc = r" Carryover basis and original holding-period start for a gifted or transferred-in acquisition."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CarryoverBasis {
    #[doc = r" Donor's total basis carried into the acquired units."]
    pub basis: Amount,
    #[doc = r" Donor's original acquisition instant (preserved as holding-period start)."]
    pub acquired_at: Timestamp,
    #[doc = r" Optional FMV floor for IRC s.1015 dual-basis loss calculations (at most `basis`)."]
    pub loss_basis: Option<Amount>,
}

#[doc = r" One Bitcoin posting of a journal, classified by the caller."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostingInput {
    #[doc = r" Custody the posting's account and connection identify."]
    pub custody: String,
    #[doc = r" Debit increases an owned asset account and credit decreases it."]
    pub side: EntrySide,
    #[doc = r" Satoshis at precision three."]
    pub amount: Amount,
    #[doc = r" Whether the posting's account holds owned Bitcoin."]
    pub owned: bool,
    #[doc = r" Whether the journal recorded the posting as a fee."]
    pub fee: bool,
}

#[doc = r" One journal's Bitcoin postings, in the order journals are applied."]
#[derive(Debug, Clone)]
pub struct JournalInput {
    #[doc = r" Stable journal identity; ties on `at` break by this text."]
    pub id: String,
    #[doc = r" Journal timestamp, used as causal and recognition time."]
    pub at: Timestamp,
    #[doc = r" Bitcoin postings only."]
    pub postings: Vec<PostingInput>,
    #[doc = r" Total basis-asset cost the same journal settles, when it carries one."]
    pub settled: Option<Amount>,
    #[doc = r" Gross basis-asset value the same journal receives before basis-asset fees, when it carries one."]
    pub proceeds: Option<Amount>,
    #[doc = r" Signed basis-asset fee on this journal (`NonNegative` for fee expense, `Negative` for"]
    #[doc = r" a net fiat rebate): adjusts FMV acquisition basis when `settled` is absent, or adjusts"]
    #[doc = r" disposal proceeds (expense deducts and enters `selling_expense`; rebate adds to proceeds)."]
    pub fiat_fee: Option<SignedAmount>,
    #[doc = "User-selected fiat price per BTC, taking precedence over settled values when supplied."]
    pub price_override: Option<Decimal>,
    #[doc = "User-selected fiat price per BTC for the journal's fee legs, kept when its principal is valued another way."]
    pub fee_price: Option<Decimal>,
    #[doc = r" Tax realization treatment for principal disposals of this journal."]
    pub treatment: DisposalTreatment,
    #[doc = r" Optional carryover basis and holding-period start for gifted acquisitions."]
    pub carryover: Option<CarryoverBasis>,
}

#[doc = r" How the basis of newly acquired bitcoin is known."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Valuation {
    #[doc = r" Fiat per bitcoin at the acquisition time."]
    Price(Decimal),
    #[doc = r" No usable valuation; the reference explains the gap."]
    Unknown(EvidenceRef),
}

#[doc = r" Which part of a payment a disposal covers."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Leg {
    #[doc = r" Bitcoin sent or paid out."]
    Principal,
    #[doc = r" Fee postings; their tax treatment is the report's to decide."]
    Fee,
}

#[doc = r" One accepted disposal leg with its selected lots."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disposed {
    #[doc = r" Principal or fee."]
    pub leg: Leg,
    #[doc = r" Selection and totals."]
    pub outcome: DisposalOutcome,
    #[doc = r" Gross basis-asset proceeds the journal itself records for this leg, when it has any: a"]
    #[doc = r" share of a sale's proceeds or the manual price for principal, or the fee price for a fee leg."]
    pub proceeds: Option<Amount>,
    #[doc = r" Signed basis-asset fee allocated to this principal leg (`NonNegative` fee expense or"]
    #[doc = r" `Negative` net fiat rebate); always absent on fee legs."]
    pub fiat_fee: Option<SignedAmount>,
    #[doc = r" Tax realization treatment for this disposal leg (fee legs are always taxable unless policy sets non-cession)."]
    pub treatment: DisposalTreatment,
    #[doc = r" Synthetic unknown-basis acquisition when part or all of this leg had no recorded prior funding."]
    pub history_gap: Option<Box<crate::Acquisition>>,
}

#[doc = r" Bitcoin a journal spent that no earlier posting funded, recorded as unknown-basis inventory."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gap {
    #[doc = r" Journal that spent the missing bitcoin."]
    pub journal: String,
    #[doc = r" Custody that spent more than its recorded balance."]
    pub custody: String,
    #[doc = r" Quantity not funded by earlier postings."]
    pub quantity: Amount,
}

#[doc = r" Why a journal could not be folded."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum FoldError<E: std::error::Error + 'static> {
    #[doc = r" The inventory rejected an event; journals must arrive in time order."]
    #[error(transparent)]
    Lot(#[from] LotError),
    #[doc = r" A posting was not satoshis at precision three."]
    #[error("journal {0} has a bitcoin posting that is not satoshis at precision three")]
    Precision(String),
    #[doc = r" The caller's valuation failed."]
    #[error("valuation failed: {0}")]
    Valuation(#[source] E),
}

#[doc = r" Streaming fold over journals; apply them in `(at, id)` order."]
#[derive(Debug)]
pub struct LotFold {
    inventory: Inventory,
    gaps: Vec<Gap>,
    events: Option<Vec<FoldEvent>>,
}

impl LotFold {
    #[doc = r" Starts from zero inventory under the chosen selection policy."]
    #[must_use]
    pub fn new(scope: PoolScope, policy: SelectionPolicy, reference: EvidenceRef) -> Self {
        Self {
            inventory: Inventory::new(scope, policy, reference),
            gaps: Vec::new(),
            events: None,
        }
    }

    #[doc = r" Also records every applied lot event, for replay under a gains policy."]
    #[must_use]
    pub fn recording(mut self) -> Self {
        self.events = Some(Vec::new());
        self
    }

    #[doc = r" Starts a recording fold that tracks custody balances and gaps without maintaining open"]
    #[doc = r" lots, for callers that immediately replay every emitted event through a gains ledger."]
    #[must_use]
    pub fn events_only(scope: PoolScope, policy: SelectionPolicy, reference: EvidenceRef) -> Self {
        Self {
            inventory: Inventory::custody_only(scope, policy, reference),
            gaps: Vec::new(),
            events: Some(Vec::new()),
        }
    }

    #[doc = r" Number of recorded events currently buffered since the last [`Self::take_events`]."]
    #[must_use]
    pub fn recorded_len(&self) -> usize {
        self.events.as_ref().map_or(0, Vec::len)
    }

    #[doc = r" Lot events recorded since the last call, in causal order; empty unless recording."]
    pub fn take_events(&mut self) -> Vec<FoldEvent> {
        self.events.as_mut().map(std::mem::take).unwrap_or_default()
    }

    fn record(&mut self, event: impl FnOnce() -> FoldEvent) {
        if let Some(events) = &mut self.events {
            events.push(event());
        }
    }

    #[doc = r" The inventory after every applied journal."]
    #[must_use]
    pub const fn inventory(&self) -> &Inventory {
        &self.inventory
    }

    #[doc = r" Applies a linked transfer's departure between journals."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the inventory's rejection, such as an insufficient custody balance."]
    pub fn depart(&mut self, plan: TransferPlan) -> Result<TransferOutcome, LotError> {
        let outcome = self.inventory.depart(plan)?;
        if let Some(fee) = &outcome.fee {
            self.record(|| {
                FoldEvent::Disposed(Disposed {
                    leg: Leg::Fee,
                    outcome: fee.clone(),
                    proceeds: None,
                    fiat_fee: None,
                    treatment: DisposalTreatment::Taxable,
                    history_gap: None,
                })
            });
        }
        let plan = &outcome.plan;
        self.record(|| FoldEvent::Departed {
            key: plan.departure().key().clone(),
            transfer: plan.id().clone(),
            from: plan.departure().custody_id().clone(),
            quantity: plan.principal(),
        });
        Ok(outcome)
    }

    #[doc = r" Applies a linked transfer's arrival between journals."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the inventory's rejection of a missing, changed or out-of-order arrival."]
    pub fn arrive(&mut self, plan: TransferPlan) -> Result<TransferOutcome, LotError> {
        let outcome = self.inventory.arrive(plan)?;
        let plan = &outcome.plan;
        self.record(|| FoldEvent::Arrived {
            key: plan.arrival().key().clone(),
            transfer: plan.id().clone(),
            to: plan.arrival().custody_id().clone(),
        });
        if let Some(fee) = &outcome.fee {
            self.record(|| {
                FoldEvent::Disposed(Disposed {
                    leg: Leg::Fee,
                    outcome: fee.clone(),
                    proceeds: None,
                    fiat_fee: None,
                    treatment: DisposalTreatment::Taxable,
                    history_gap: None,
                })
            });
        }
        Ok(outcome)
    }

    #[doc = r" Spends that exceeded the postings seen so far."]
    #[must_use]
    pub fn gaps(&self) -> &[Gap] {
        &self.gaps
    }

    #[doc = r" Applies one journal. A net increase across owned accounts is an acquisition valued by"]
    #[doc = r" `value` (called only then) or by the journal's own settled cost; a net decrease is a"]
    #[doc = r" disposal of principal and fee legs; matching increases and decreases are transfers"]
    #[doc = r" that keep their lots and basis. When a pure disposal carries journal proceeds they are"]
    #[doc = r" shared over its principal legs pro rata by quantity, the last leg taking the remainder;"]
    #[doc = r" fee legs never take a share. A journal's fee price values its fee legs."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns out-of-order or inconsistent events, non-satoshi postings or a failed valuation."]
    pub fn apply<E: std::error::Error + 'static>(
        &mut self,
        journal: &JournalInput,
        value: impl FnOnce() -> Result<Valuation, E>,
    ) -> Result<Vec<Disposed>, FoldError<E>> {
        self.apply_in_slot(journal, &journal.id, value)
    }

    #[doc = "Applies a journal in the supplied equal-time ordering slot, preserving the journal’s own lot identities, provenance and economic timestamp."]
    #[doc = "# Errors"]
    #[doc = "Returns the same posting, valuation and causal-order errors as applying a journal in its own slot."]
    pub fn apply_in_slot<E: std::error::Error + 'static>(
        &mut self,
        journal: &JournalInput,
        slot: &str,
        value: impl FnOnce() -> Result<Valuation, E>,
    ) -> Result<Vec<Disposed>, FoldError<E>> {
        let plan = plan::plan(journal)?;
        apply::apply(self, journal, slot, &plan, value)
    }
}

#[doc = r" `quantity` satoshis at `price` fiat per bitcoin, truncated toward zero to `precision` digits."]
#[doc = "# Errors"]
#[doc = "Returns invalid quantity precision or exact amount overflow, negative or precision errors."]
pub fn fiat_value(quantity: Amount, price: Decimal, precision: u8) -> Result<Amount, LotError> {
    if quantity.precision() != 3 {
        return Err(LotError::InvalidQuantity);
    }
    Ok(quantity.scale_by_decimal_floor(price, 8, precision)?)
}
