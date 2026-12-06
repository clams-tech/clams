#![doc = "Applies a custody spend to inventory, settling any history-gap disposal directly with unknown basis."]

use clams_ledger::Amount;

use super::apply::{Sequence, acquire, amount, fee_proceeds};
use super::plan::Spend;
use super::{Disposed, FoldEvent, Gap, Leg, LotFold};
use crate::pool::{add_totals, empty_totals};
use crate::realized_gains::SignedAmount;
use crate::{
    Acquisition, Basis, CustodyCredit, CustodyEvent, CustodyId, CustodySpend, Disposal,
    DisposalOutcome, DisposalTreatment, EventKey, EvidenceRef, LotError, LotSelection,
    PaymentAllocation, PaymentEvent, PoolId, PoolScope,
};

struct GapPlan {
    moved_gap: i128,
    principal_gap: i128,
    fee_gap: i128,
    funded_principal: i128,
    funded_fee: i128,
    funded_gross: i128,
}

impl GapPlan {
    fn from_spend(spend: &Spend, held: i128) -> Self {
        let missing = spend.gross.saturating_sub(held).max(0);
        let disposed_total = spend.principal.saturating_add(spend.fee);
        let disposed_gap = missing.min(disposed_total);
        let moved_gap = missing.saturating_sub(disposed_gap);
        let principal_gap = disposed_gap.min(spend.principal);
        let fee_gap = disposed_gap.saturating_sub(principal_gap);
        Self {
            moved_gap,
            principal_gap,
            fee_gap,
            funded_principal: spend.principal.saturating_sub(principal_gap),
            funded_fee: spend.fee.saturating_sub(fee_gap),
            funded_gross: spend.gross.saturating_sub(disposed_gap),
        }
    }
}

pub(super) fn spend_custody(
    fold: &mut LotFold,
    sequence: &mut Sequence<'_>,
    spend: &Spend,
    proceeds: Option<Amount>,
    fiat_fee: Option<SignedAmount>,
) -> Result<Vec<Disposed>, LotError> {
    let custody = CustodyId::try_new(&spend.custody)?;
    let held = fold.inventory.custody_quantity(&custody).value().mantissa();
    let plan = GapPlan::from_spend(spend, held);
    if held < spend.gross {
        let missing = spend.gross.saturating_sub(held);
        fold.gaps.push(Gap {
            journal: sequence.journal.id.clone(),
            custody: spend.custody.clone(),
            quantity: amount(missing)?,
        });
    }
    if plan.moved_gap > 0 {
        let reference = super::provenance::history_gap(&sequence.journal.id)?;
        acquire(
            fold,
            sequence,
            &spend.custody,
            plan.moved_gap,
            Basis::Unknown { reference },
        )?;
    }
    let principal_gap = make_gap_acquisition(fold, sequence, &custody, plan.principal_gap)?;
    let fee_gap = make_gap_acquisition(fold, sequence, &custody, plan.fee_gap)?;
    let credits = spend
        .credits
        .iter()
        .map(|(target, quantity)| {
            CustodyCredit::try_new(CustodyId::try_new(target)?, amount(*quantity)?)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let key = sequence.key()?;
    let pool = fold.inventory.scope().id().clone();
    let evidence = sequence.evidence.clone();
    let funded = apply_funded(fold, &key, &pool, &evidence, &custody, &credits, &plan)?;
    let legs = build_legs(
        fold,
        sequence,
        &key,
        &custody,
        LegInputs {
            funded_principal: funded.principal,
            principal_gap,
            funded_fee: funded.fee,
            fee_gap,
            proceeds,
            fiat_fee,
        },
    )?;
    record_spend(fold, &legs, &key, funded.spend.as_ref());
    Ok(legs)
}

struct FundedOutcome {
    principal: Option<DisposalOutcome>,
    fee: Option<DisposalOutcome>,
    spend: Option<CustodySpend>,
}

fn apply_funded(
    fold: &mut LotFold,
    key: &EventKey,
    pool: &PoolId,
    evidence: &EvidenceRef,
    custody: &CustodyId,
    credits: &[CustodyCredit],
    plan: &GapPlan,
) -> Result<FundedOutcome, LotError> {
    if plan.funded_gross == 0 {
        fold.inventory.advance_cursor(pool, key)?;
        return Ok(FundedOutcome {
            principal: None,
            fee: None,
            spend: None,
        });
    }
    let custody_spend = CustodySpend::try_new(
        custody.clone(),
        amount(plan.funded_gross)?,
        credits,
        amount(plan.funded_fee)?,
    )?;
    if plan.funded_principal > 0 {
        let event = PaymentEvent::try_new(
            key.clone(),
            pool.clone(),
            evidence.clone(),
            custody_spend,
            PaymentAllocation::PrincipalThenFee,
        )?;
        let outcome = fold.inventory.apply_payment(event)?;
        return Ok(FundedOutcome {
            principal: Some(outcome.principal),
            fee: outcome.fee,
            spend: Some(outcome.event.spend().clone()),
        });
    }
    let event = CustodyEvent::try_new(key.clone(), pool.clone(), evidence.clone(), custody_spend)?;
    let outcome = fold.inventory.apply_custody(event)?;
    Ok(FundedOutcome {
        principal: None,
        fee: outcome.fee,
        spend: Some(outcome.event.spend().clone()),
    })
}

struct LegInputs {
    funded_principal: Option<DisposalOutcome>,
    principal_gap: Option<Acquisition>,
    funded_fee: Option<DisposalOutcome>,
    fee_gap: Option<Acquisition>,
    proceeds: Option<Amount>,
    fiat_fee: Option<SignedAmount>,
}

fn build_legs(
    fold: &LotFold,
    sequence: &Sequence<'_>,
    key: &EventKey,
    custody: &CustodyId,
    inputs: LegInputs,
) -> Result<Vec<Disposed>, LotError> {
    let scope = fold.inventory.scope();
    let mut legs = Vec::new();
    if inputs.funded_principal.is_some() || inputs.principal_gap.is_some() {
        let outcome = merge_gap(
            scope,
            key,
            &sequence.evidence,
            custody,
            inputs.funded_principal,
            inputs.principal_gap.as_ref(),
        )?;
        legs.push(Disposed {
            leg: Leg::Principal,
            outcome,
            proceeds: inputs.proceeds,
            fiat_fee: inputs.fiat_fee,
            treatment: sequence.journal.treatment,
            history_gap: inputs.principal_gap.map(Box::new),
        });
    }
    if inputs.funded_fee.is_some() || inputs.fee_gap.is_some() {
        let outcome = merge_gap(
            scope,
            key,
            &sequence.evidence,
            custody,
            inputs.funded_fee,
            inputs.fee_gap.as_ref(),
        )?;
        let fee_value = fee_proceeds(fold, sequence.journal, outcome.disposal.quantity())?;
        legs.push(Disposed {
            leg: Leg::Fee,
            proceeds: fee_value,
            fiat_fee: None,
            treatment: DisposalTreatment::Taxable,
            outcome,
            history_gap: inputs.fee_gap.map(Box::new),
        });
    }
    Ok(legs)
}

fn make_gap_acquisition(
    fold: &LotFold,
    sequence: &mut Sequence<'_>,
    custody: &CustodyId,
    quantity: i128,
) -> Result<Option<Acquisition>, LotError> {
    if quantity == 0 {
        return Ok(None);
    }
    let reference = super::provenance::history_gap(&sequence.journal.id)?;
    let acquisition = Acquisition::try_new(
        sequence.key()?,
        fold.inventory.scope().id().clone(),
        sequence.evidence.clone(),
        custody.clone(),
        amount(quantity)?,
        Basis::Unknown { reference },
    )?;
    Ok(Some(acquisition))
}

fn merge_gap(
    scope: &PoolScope,
    key: &EventKey,
    evidence: &EvidenceRef,
    custody: &CustodyId,
    funded: Option<DisposalOutcome>,
    gap: Option<&Acquisition>,
) -> Result<DisposalOutcome, LotError> {
    let Some(gap) = gap else {
        return funded.ok_or(LotError::InvalidQuantity);
    };
    let gap_selection = LotSelection {
        acquisition: gap.clone(),
        quantity: gap.quantity(),
        basis: gap.basis().clone(),
    };
    match funded {
        None => {
            let disposal = Disposal::try_new(
                key.clone(),
                scope.id().clone(),
                evidence.clone(),
                custody.clone(),
                gap.quantity(),
            )?;
            let totals = add_totals(
                &empty_totals(scope.zero_basis()),
                gap.quantity(),
                gap.basis(),
            )?;
            Ok(DisposalOutcome {
                scope: scope.clone(),
                disposal,
                selections: vec![gap_selection],
                totals,
            })
        }
        Some(mut outcome) => {
            let total_quantity = outcome.disposal.quantity().checked_add(gap.quantity())?;
            outcome.disposal = Disposal::try_new(
                outcome.disposal.key().clone(),
                outcome.disposal.pool().clone(),
                outcome.disposal.evidence().clone(),
                outcome.disposal.custody_id().clone(),
                total_quantity,
            )?;
            let mut selections = Vec::with_capacity(outcome.selections.len().saturating_add(1));
            selections.push(gap_selection);
            selections.extend(outcome.selections);
            outcome.selections = selections;
            outcome.totals = add_totals(&outcome.totals, gap.quantity(), gap.basis())?;
            Ok(outcome)
        }
    }
}

fn record_spend(
    fold: &mut LotFold,
    legs: &[Disposed],
    key: &EventKey,
    spend: Option<&CustodySpend>,
) {
    for leg in legs {
        fold.record(|| FoldEvent::Disposed(leg.clone()));
    }
    let Some(spend) = spend else {
        return;
    };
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
