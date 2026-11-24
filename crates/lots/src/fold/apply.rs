#![doc = r" Applies a journal plan to the inventory, recording unfunded spends as unknown-basis gaps."]

use clams_ledger::Amount;

use super::plan::{Plan, Spend};
use super::{Disposed, FoldError, FoldEvent, Gap, JournalInput, Leg, LotFold, Valuation};
use crate::realized_gains::SignedAmount;
use crate::{
    Acquisition, Basis, CustodyCredit, CustodyEvent, CustodyId, CustodySpend, EventId, EventKey,
    EvidenceRef, LotError, PaymentAllocation, PaymentEvent, fiat_value,
};

struct Sequence<'a> {
    journal: &'a JournalInput,
    slot: &'a str,
    evidence: EvidenceRef,
    next: u32,
}

impl Sequence<'_> {
    fn key(&mut self) -> Result<EventKey, LotError> {
        self.next = self.next.saturating_add(1);
        let id = EventId::try_new(&format!("{} {:04}", self.journal.id, self.next))?;
        let key = EventKey::new(self.journal.at, id);
        if self.slot == self.journal.id {
            return Ok(key);
        }
        Ok(key.ordered_as(EventId::try_new(&format!(
            "{} {:04}",
            self.slot, self.next
        ))?))
    }
}

fn amount(mantissa: i128) -> Result<Amount, LotError> {
    let msats = u64::try_from(mantissa).or(Err(LotError::InvalidQuantity))?;
    Ok(Amount::from_msats(msats))
}

pub(super) fn apply<E: std::error::Error + 'static>(
    fold: &mut LotFold,
    journal: &JournalInput,
    slot: &str,
    plan: &Plan,
    value: impl FnOnce() -> Result<Valuation, E>,
) -> Result<Vec<Disposed>, FoldError<E>> {
    let mut sequence = Sequence {
        journal,
        slot,
        evidence: super::provenance::journal_evidence(&journal.id)?,
        next: 0,
    };
    let mut disposed = Vec::new();
    let shares = principal_proceeds(journal, plan, fold.inventory.scope().basis_precision())?;
    let fee_shares = principal_fiat_fees(journal, plan)?;
    for ((spend, proceeds), fiat_fee) in plan.spends.iter().zip(shares).zip(fee_shares) {
        disposed.extend(spend_custody(
            fold,
            &mut sequence,
            spend,
            proceeds,
            fiat_fee,
        )?);
    }
    if !plan.acquisitions.is_empty() {
        let valuation = match (journal.carryover, journal.price_override, journal.settled) {
            (None, Some(price), _) => Some(Valuation::Price(price)),
            (Some(_), _, _) | (None, None, Some(_)) => None,
            (None, None, None) => Some(value().map_err(FoldError::Valuation)?),
        };
        let quantities: Vec<i128> = plan.acquisitions.iter().map(|(_, qty)| *qty).collect();
        let settled_total = journal
            .carryover
            .map(|carryover| carryover.basis)
            .or_else(|| journal.settled.filter(|_| journal.price_override.is_none()));
        let settled_shares = allocate_by_quantity(settled_total, &quantities)?;
        let loss_shares = allocate_by_quantity(
            journal.carryover.and_then(|carryover| carryover.loss_basis),
            &quantities,
        )?;
        let fee_shares = allocate_signed_by_quantity(
            journal.fiat_fee.filter(|_| {
                journal.carryover.is_none()
                    && journal.price_override.is_none()
                    && journal.settled.is_none()
            }),
            &quantities,
        )?;
        let holding_start = journal.carryover.map(|carryover| carryover.acquired_at);
        for ((((custody, quantity), settled_share), fee_share), loss_share) in plan
            .acquisitions
            .iter()
            .zip(settled_shares)
            .zip(fee_shares)
            .zip(loss_shares)
        {
            let basis = acquisition_basis(
                fold,
                settled_share,
                fee_share,
                valuation.as_ref(),
                amount(*quantity)?,
            )?;
            acquire_with(
                fold,
                &mut sequence,
                custody,
                *quantity,
                basis,
                holding_start,
                loss_share,
            )?;
        }
    }
    Ok(disposed)
}

fn principal_proceeds(
    journal: &JournalInput,
    plan: &Plan,
    precision: u8,
) -> Result<Vec<Option<Amount>>, LotError> {
    if let Some(price) = journal.price_override {
        return plan
            .spends
            .iter()
            .map(|spend| {
                if spend.principal == 0 {
                    return Ok(None);
                }
                Ok(Some(fiat_value(
                    amount(spend.principal)?,
                    price,
                    precision,
                )?))
            })
            .collect();
    }
    let quantities: Vec<i128> = plan.spends.iter().map(|spend| spend.principal).collect();
    allocate_by_quantity(
        journal.proceeds.filter(|_| plan.acquisitions.is_empty()),
        &quantities,
    )
}

fn principal_fiat_fees(
    journal: &JournalInput,
    plan: &Plan,
) -> Result<Vec<Option<SignedAmount>>, LotError> {
    let quantities: Vec<i128> = plan.spends.iter().map(|spend| spend.principal).collect();
    allocate_signed_by_quantity(
        journal
            .fiat_fee
            .filter(|_| journal.price_override.is_none() && plan.acquisitions.is_empty()),
        &quantities,
    )
}

fn allocate_signed_by_quantity(
    total: Option<SignedAmount>,
    quantities: &[i128],
) -> Result<Vec<Option<SignedAmount>>, LotError> {
    let Some(total) = total else {
        return Ok(vec![None; quantities.len()]);
    };
    let shares = allocate_by_quantity(Some(total.magnitude()), quantities)?;
    Ok(shares
        .into_iter()
        .map(|share| {
            share.map(|amount| match total {
                SignedAmount::Negative(_) if !amount.value().is_zero() => {
                    SignedAmount::Negative(amount)
                }
                SignedAmount::NonNegative(_) | SignedAmount::Negative(_) => {
                    SignedAmount::NonNegative(amount)
                }
            })
        })
        .collect())
}

fn allocate_by_quantity(
    total: Option<Amount>,
    quantities: &[i128],
) -> Result<Vec<Option<Amount>>, LotError> {
    let Some(mut remaining) = total else {
        return Ok(vec![None; quantities.len()]);
    };
    let sum = quantities
        .iter()
        .try_fold(0_i128, |sum, quantity| sum.checked_add(*quantity))
        .ok_or(LotError::InvalidQuantity)?;
    if sum == 0 {
        return Ok(vec![None; quantities.len()]);
    }
    let mut quantity_left = amount(sum)?;
    let mut shares = Vec::with_capacity(quantities.len());
    for &raw in quantities {
        if raw == 0 {
            shares.push(None);
            continue;
        }
        let quantity = amount(raw)?;
        let (share, _) = remaining.split_proportional_floor(quantity, quantity_left)?;
        remaining = remaining.checked_sub(share)?;
        quantity_left = quantity_left.checked_sub(quantity)?;
        shares.push(Some(share));
    }
    Ok(shares)
}

fn acquire(
    fold: &mut LotFold,
    sequence: &mut Sequence<'_>,
    custody: &str,
    quantity: i128,
    basis: Basis,
) -> Result<(), LotError> {
    acquire_with(fold, sequence, custody, quantity, basis, None, None)
}

fn acquire_with(
    fold: &mut LotFold,
    sequence: &mut Sequence<'_>,
    custody: &str,
    quantity: i128,
    basis: Basis,
    holding_start: Option<clams_ledger::DateTime<clams_ledger::Utc>>,
    loss_basis: Option<Amount>,
) -> Result<(), LotError> {
    let mut acquisition = Acquisition::try_new(
        sequence.key()?,
        fold.inventory.scope().id().clone(),
        sequence.evidence.clone(),
        CustodyId::try_new(custody)?,
        amount(quantity)?,
        basis,
    )?;
    if let Some(start) = holding_start {
        acquisition = acquisition.with_holding_period_start(start)?;
    }
    if let Some(floor) = loss_basis {
        acquisition = acquisition.with_loss_basis(floor)?;
    }
    fold.inventory.acquire(acquisition.clone())?;
    fold.record(|| FoldEvent::Acquired(acquisition));
    Ok(())
}

fn acquisition_basis(
    fold: &LotFold,
    settled: Option<Amount>,
    fiat_fee: Option<SignedAmount>,
    valuation: Option<&Valuation>,
    quantity: Amount,
) -> Result<Basis, LotError> {
    if let Some(share) = settled {
        return Ok(Basis::Known(share));
    }
    match valuation {
        Some(Valuation::Price(price)) => {
            let mut basis = fiat_value(quantity, *price, fold.inventory.scope().basis_precision())?;
            match fiat_fee {
                Some(SignedAmount::NonNegative(fee)) => {
                    basis = basis.checked_add(fee)?;
                }
                Some(SignedAmount::Negative(rebate)) => {
                    basis = if basis.value() >= rebate.value() {
                        basis.checked_sub(rebate)?
                    } else {
                        Amount::zero(basis.precision())?
                    };
                }
                None => {}
            }
            Ok(Basis::Known(basis))
        }
        Some(Valuation::Unknown(reference)) => Ok(Basis::Unknown {
            reference: reference.clone(),
        }),
        None => Err(LotError::InvalidQuantity),
    }
}

fn fee_proceeds(
    fold: &LotFold,
    journal: &JournalInput,
    fee: Amount,
) -> Result<Option<Amount>, LotError> {
    journal
        .fee_price
        .map(|price| fiat_value(fee, price, fold.inventory.scope().basis_precision()))
        .transpose()
}

fn spend_custody(
    fold: &mut LotFold,
    sequence: &mut Sequence<'_>,
    spend: &Spend,
    proceeds: Option<Amount>,
    fiat_fee: Option<SignedAmount>,
) -> Result<Vec<Disposed>, LotError> {
    let custody = CustodyId::try_new(&spend.custody)?;
    let held = fold.inventory.custody_quantity(&custody).value().mantissa();
    if held < spend.gross {
        let missing = spend.gross.saturating_sub(held);
        let reference = super::provenance::history_gap(&sequence.journal.id)?;
        acquire(
            fold,
            sequence,
            &spend.custody,
            missing,
            Basis::Unknown { reference },
        )?;
        fold.gaps.push(Gap {
            journal: sequence.journal.id.clone(),
            quantity: amount(missing)?,
        });
    }
    let credits = spend
        .credits
        .iter()
        .map(|(target, quantity)| {
            CustodyCredit::try_new(CustodyId::try_new(target)?, amount(*quantity)?)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let fee = amount(spend.fee)?;
    let custody_spend = CustodySpend::try_new(custody, amount(spend.gross)?, &credits, fee)?;
    let key = sequence.key()?;
    let pool = fold.inventory.scope().id().clone();
    let evidence = sequence.evidence.clone();
    if spend.principal > 0 {
        let event = PaymentEvent::try_new(
            key,
            pool,
            evidence,
            custody_spend,
            PaymentAllocation::PrincipalThenFee,
        )?;
        let outcome = fold.inventory.apply_payment(event)?;
        let mut legs = vec![Disposed {
            leg: Leg::Principal,
            outcome: outcome.principal,
            proceeds,
            fiat_fee,
            treatment: sequence.journal.treatment,
        }];
        if let Some(outcome) = outcome.fee {
            legs.push(Disposed {
                leg: Leg::Fee,
                proceeds: fee_proceeds(fold, sequence.journal, outcome.disposal.quantity())?,
                fiat_fee: None,
                treatment: crate::DisposalTreatment::Taxable,
                outcome,
            });
        }
        record_spend(fold, &legs, outcome.event.key(), outcome.event.spend());
        return Ok(legs);
    }
    let event = CustodyEvent::try_new(key, pool, evidence, custody_spend)?;
    let outcome = fold.inventory.apply_custody(event)?;
    let legs = outcome
        .fee
        .map(|fee| {
            Ok::<_, LotError>(Disposed {
                leg: Leg::Fee,
                proceeds: fee_proceeds(fold, sequence.journal, fee.disposal.quantity())?,
                fiat_fee: None,
                treatment: crate::DisposalTreatment::Taxable,
                outcome: fee,
            })
        })
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    record_spend(fold, &legs, outcome.event.key(), outcome.event.spend());
    Ok(legs)
}

#[doc = r" Records a spend's disposal legs, then its credits to other owned custodies."]
fn record_spend(fold: &mut LotFold, legs: &[Disposed], key: &EventKey, spend: &CustodySpend) {
    for leg in legs {
        fold.record(|| FoldEvent::Disposed(leg.clone()));
    }
    for credit in spend.credits() {
        if credit.custody_id() != spend.custody_id() {
            fold.record(|| FoldEvent::Moved {
                key: key.clone(),
                from: spend.custody_id().clone(),
                to: credit.custody_id().clone(),
                quantity: credit.quantity(),
            });
        }
    }
}
