#![doc = r" Realized gain calculation for a disposal and its selections."]

use clams_ledger::Amount;

use super::{
    DisposalGains, DisposalLeg, GainRow, GainsError, Proceeds, ProceedsValue, RowSelection,
    SignedAmount,
};
use crate::pool::{add_totals, empty_totals};
use crate::{Basis, Disposal, DisposalOutcome, LotSelection, PoolScope};

#[doc = r" Allocates explicit proceeds over existing economic selections without changing inventory."]
#[doc = r""]
#[doc = r" The caller guarantees authentic FIFO outcomes and supporting history. Public"]
#[doc = r" outcome fields are checked for internal consistency, not historical truth."]
#[doc = r" # Errors"]
#[doc = r" Rejects bounds, scope, order, inconsistent selections/totals or exact overflow."]
pub fn calculate_disposal(
    outcome: &DisposalOutcome,
    leg: DisposalLeg,
    proceeds: &Proceeds,
    max_rows: usize,
) -> Result<DisposalGains, GainsError> {
    validate(outcome, proceeds, max_rows)?;
    let selections = outcome
        .selections
        .iter()
        .cloned()
        .map(RowSelection::from)
        .collect();
    allocate(
        outcome.scope.clone(),
        outcome.disposal.clone(),
        selections,
        leg,
        proceeds,
    )
}

#[doc = r" Allocates proceeds over selections by cumulative quantity, without validation."]
pub(crate) fn allocate(
    scope: PoolScope,
    disposal: Disposal,
    selections: Vec<RowSelection>,
    leg: DisposalLeg,
    proceeds: &Proceeds,
) -> Result<DisposalGains, GainsError> {
    let mut cumulative = Amount::from_msats(0);
    let mut allocated = Amount::zero(proceeds.precision())?;
    let mut totals = empty_totals(scope.zero_basis());
    let mut rows = Vec::with_capacity(selections.len());
    for selection in selections {
        totals = add_totals(&totals, selection.quantity, &selection.basis)?;
        rows.push(calculate_row(
            selection,
            disposal.quantity(),
            proceeds,
            &mut cumulative,
            &mut allocated,
        )?);
    }
    Ok(DisposalGains {
        scope,
        disposal,
        totals,
        leg,
        proceeds: proceeds.clone(),
        rows,
    })
}

#[doc = r" Builds a non-realization disposal (e.g., gift given, donation, spousal transfer) where each"]
#[doc = r" selected row carries proceeds equal to its own basis and realizes zero gain or loss."]
pub(crate) fn allocate_non_realization(
    scope: PoolScope,
    disposal: Disposal,
    selections: Vec<RowSelection>,
    leg: DisposalLeg,
    proceeds: &Proceeds,
) -> Result<DisposalGains, GainsError> {
    let zero_gain = Amount::zero(scope.basis_precision())?;
    let mut totals = empty_totals(scope.zero_basis());
    let mut rows = Vec::with_capacity(selections.len());
    for selection in selections {
        totals = add_totals(&totals, selection.quantity, &selection.basis)?;
        let (row_proceeds, gain) = match &selection.basis {
            Basis::Known(basis) => (
                ProceedsValue::Known(SignedAmount::NonNegative(*basis)),
                Some(super::SignedGain::Gain(zero_gain)),
            ),
            Basis::Unknown { reference } => (
                ProceedsValue::Unknown {
                    reference: reference.clone(),
                },
                None,
            ),
        };
        rows.push(GainRow {
            selection,
            proceeds: row_proceeds,
            gain,
        });
    }
    Ok(DisposalGains {
        scope,
        disposal,
        totals,
        leg,
        proceeds: proceeds.clone(),
        rows,
    })
}

#[doc = r" Applies IRC s.1015 dual-basis adjustment to any taxable row whose acquisition carries an"]
#[doc = r" FMV loss-basis floor below its gain basis, using cumulative-floor allocated loss bases when"]
#[doc = r" supplied."]
pub(crate) fn apply_dual_basis(
    gains: &mut DisposalGains,
    loss_bases: &[Option<Amount>],
) -> Result<(), GainsError> {
    let mut changed = false;
    let zero_gain = Amount::zero(gains.scope.basis_precision())?;
    for (index, row) in gains.rows.iter_mut().enumerate() {
        let Some(acquisition) = row.selection.source.acquisition() else {
            continue;
        };
        let Some(total_floor) = acquisition.loss_basis() else {
            continue;
        };
        let (ProceedsValue::Known(proceeds), Basis::Known(gain_basis)) =
            (&row.proceeds, &row.selection.basis)
        else {
            continue;
        };
        let floor = match loss_bases.get(index).copied().flatten() {
            Some(exact) => exact,
            None if row.selection.quantity == acquisition.quantity() => total_floor,
            None => {
                total_floor
                    .split_proportional_floor(row.selection.quantity, acquisition.quantity())?
                    .0
            }
        };
        let floor = if floor.value() > gain_basis.value() {
            *gain_basis
        } else {
            floor
        };
        let (new_basis, new_gain) = match *proceeds {
            SignedAmount::NonNegative(amount) if amount.value() >= gain_basis.value() => continue,
            SignedAmount::NonNegative(amount) if amount.value() > floor.value() => {
                (amount, super::SignedGain::Gain(zero_gain))
            }
            SignedAmount::NonNegative(_) | SignedAmount::Negative(_) => {
                (floor, proceeds.less(floor)?)
            }
        };
        row.selection.basis = Basis::Known(new_basis);
        row.gain = Some(new_gain);
        changed = true;
    }
    if changed {
        let mut totals = empty_totals(gains.scope.zero_basis());
        for row in &gains.rows {
            totals = add_totals(&totals, row.selection.quantity, &row.selection.basis)?;
        }
        gains.totals = totals;
    }
    Ok(())
}

fn calculate_row(
    selection: RowSelection,
    disposal_quantity: Amount,
    proceeds: &Proceeds,
    cumulative: &mut Amount,
    allocated: &mut Amount,
) -> Result<GainRow, GainsError> {
    *cumulative = (*cumulative).checked_add(selection.quantity)?;
    let value = match proceeds.value() {
        ProceedsValue::Known(total) => {
            let (through, _) = total
                .magnitude()
                .split_proportional_floor(*cumulative, disposal_quantity)?;
            let current = through.checked_sub(*allocated)?;
            *allocated = through;
            ProceedsValue::Known(SignedAmount::with_sign(*total, current))
        }
        ProceedsValue::Unknown { reference } => ProceedsValue::Unknown {
            reference: reference.clone(),
        },
    };
    let gain = match (&value, &selection.basis) {
        (ProceedsValue::Known(proceeds), Basis::Known(basis)) => Some(proceeds.less(*basis)?),
        _ => None,
    };
    Ok(GainRow {
        selection,
        proceeds: value,
        gain,
    })
}

fn validate(
    outcome: &DisposalOutcome,
    proceeds: &Proceeds,
    max_rows: usize,
) -> Result<(), GainsError> {
    if max_rows == 0 || outcome.selections.len() > max_rows {
        return Err(GainsError::Limit);
    }
    let scope = &outcome.scope;
    if outcome.disposal.pool() != scope.id()
        || proceeds.asset() != scope.basis_asset()
        || proceeds.precision() != scope.basis_precision()
    {
        return Err(GainsError::Scope);
    }
    if outcome.selections.is_empty() {
        return Err(GainsError::Outcome);
    }
    let totals = validate_selections(outcome)?;
    validate_totals(outcome, totals)?;
    validate_unique_acquisition_ids(outcome)
}

fn validate_selections(outcome: &DisposalOutcome) -> Result<(Amount, Amount, Amount), GainsError> {
    let mut quantity = Amount::from_msats(0);
    let mut known = Amount::zero(outcome.scope.basis_precision())?;
    let mut unknown = Amount::from_msats(0);
    for selection in &outcome.selections {
        validate_selection(selection, outcome)?;
        quantity = quantity.checked_add(selection.quantity)?;
        match &selection.basis {
            Basis::Known(value) => known = known.checked_add(*value)?,
            Basis::Unknown { .. } => unknown = unknown.checked_add(selection.quantity)?,
        }
    }
    Ok((quantity, known, unknown))
}

fn validate_selection(
    selection: &LotSelection,
    outcome: &DisposalOutcome,
) -> Result<(), GainsError> {
    let acquisition = &selection.acquisition;
    if acquisition.pool() != outcome.scope.id() {
        return Err(GainsError::Scope);
    }
    if acquisition.key() >= outcome.disposal.key()
        || acquisition.key().id() == outcome.disposal.key().id()
        || selection.quantity.precision() != 3
        || selection.quantity.value().is_zero()
        || selection.quantity.value() > acquisition.quantity().value()
    {
        return Err(GainsError::Outcome);
    }
    validate_basis(selection, outcome.scope.basis_precision())
}

fn validate_totals(
    outcome: &DisposalOutcome,
    (quantity, known, unknown): (Amount, Amount, Amount),
) -> Result<(), GainsError> {
    if quantity != outcome.disposal.quantity()
        || quantity != outcome.totals.quantity
        || known != outcome.totals.known_basis
        || unknown != outcome.totals.unknown_basis_quantity
    {
        return Err(GainsError::Outcome);
    }
    Ok(())
}

fn validate_unique_acquisition_ids(outcome: &DisposalOutcome) -> Result<(), GainsError> {
    let mut ids = std::collections::BTreeSet::new();
    for selection in &outcome.selections {
        if !ids.insert(selection.acquisition.key().id()) {
            return Err(GainsError::Outcome);
        }
    }
    Ok(())
}

fn validate_basis(selection: &LotSelection, precision: u8) -> Result<(), GainsError> {
    match (selection.acquisition.basis(), &selection.basis) {
        (Basis::Known(original), Basis::Known(selected)) => {
            validate_known_basis(selection, original, selected, precision)
        }
        (
            Basis::Unknown {
                reference: original,
            },
            Basis::Unknown {
                reference: selected,
            },
        ) if original == selected => Ok(()),
        _ => Err(GainsError::Outcome),
    }
}

fn validate_known_basis(
    selection: &LotSelection,
    original: &Amount,
    selected: &Amount,
    precision: u8,
) -> Result<(), GainsError> {
    if original.precision() != precision || selected.precision() != precision {
        return Err(GainsError::Scope);
    }
    if selected.value() > original.value() {
        return Err(GainsError::Outcome);
    }
    let (floor, _) =
        original.split_proportional_floor(selection.quantity, selection.acquisition.quantity())?;
    let selected_units = selected.value().mantissa();
    let floor_units = floor.value().mantissa();

    let difference = selected_units
        .checked_sub(floor_units)
        .ok_or(GainsError::Outcome)?;
    if !(-1..=2).contains(&difference) {
        return Err(GainsError::Outcome);
    }
    if selection.quantity == selection.acquisition.quantity() && selected != original {
        return Err(GainsError::Outcome);
    }
    Ok(())
}
