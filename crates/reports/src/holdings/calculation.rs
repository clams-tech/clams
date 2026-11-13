#![doc = r" Building the holdings report and valuing its locations."]

use clams_ledger::Amount;
use clams_lots::{Basis, CustodyBalance, Inventory, PendingTransfer};

use super::{
    HoldingGain, HoldingRow, HoldingsContext, HoldingsError, HoldingsLimits, HoldingsReport,
    HoldingsTotals, HoldingsValuation,
};

#[doc = r" Projects already validated remaining inventory without replay or mutation."]
#[doc = r""]
#[doc = r" Caller asserts an immutable snapshot and all supporting history through the"]
#[doc = r" inclusive cutoff. Completeness cannot be inferred from a cursor or balance."]
#[doc = r" Valuation covers the whole economic pool, including principal in transit."]
#[doc = r" # Errors"]
#[doc = r" Rejects exceeded bounds, incompatible valuation/cutoff and exact overflow."]
pub fn build_holdings_report(
    inventory: &Inventory,
    context: &HoldingsContext,
    valuation: Option<&HoldingsValuation>,
    limits: HoldingsLimits,
) -> Result<HoldingsReport, HoldingsError> {
    validate(inventory, context, valuation, limits)?;
    let source_totals = inventory.totals();
    let zero = Amount::zero(inventory.scope().basis_precision())?;
    let mut totals = HoldingsTotals {
        quantity: source_totals.quantity,
        known_basis: source_totals.known_basis,
        unknown_basis_quantity: source_totals.unknown_basis_quantity,
        custody_quantity: Amount::from_msats(0),
        in_transit_quantity: Amount::from_msats(0),
        total_value: valuation.map(|v| v.total),
        unknown_basis_value: valuation.map(|_| zero),
        known_gain: None,
        known_gain_quantity: Amount::from_msats(0),
    };
    let mut allocator = PoolValuationAllocator {
        valuation,
        total_quantity: totals.quantity,
        cumulative_quantity: Amount::from_msats(0),
        allocated_value: zero,
    };
    let mut known_value = zero;
    let rows = project_open_lots(
        inventory,
        &mut allocator,
        zero,
        &mut known_value,
        &mut totals,
    )?;
    if valuation.is_some() {
        totals.known_gain = Some(HoldingGain::difference(known_value, totals.known_basis)?);
    }
    let locations = project_locations(inventory, &mut totals)?;

    totals
        .custody_quantity
        .checked_add(totals.in_transit_quantity)?;
    Ok(HoldingsReport {
        scope: inventory.scope().clone(),
        policy: inventory.policy(),
        origin: inventory.origin().clone(),
        cursor: inventory.cursor().cloned(),
        context: context.clone(),
        valuation: valuation.cloned(),
        rows,
        custody: locations.custody,
        pending: locations.pending,
        totals,
    })
}

struct LocationProjection {
    custody: Vec<CustodyBalance>,
    pending: Vec<PendingTransfer>,
}

fn project_locations(
    inventory: &Inventory,
    totals: &mut HoldingsTotals,
) -> Result<LocationProjection, HoldingsError> {
    let custody: Vec<_> = inventory.custody_balances().collect();
    for position in &custody {
        totals.custody_quantity = totals.custody_quantity.checked_add(position.quantity)?;
    }
    let pending: Vec<_> = inventory.pending_transfers().cloned().collect();
    for transfer in &pending {
        totals.in_transit_quantity = totals
            .in_transit_quantity
            .checked_add(transfer.plan().principal())?;
    }
    Ok(LocationProjection { custody, pending })
}

fn validate(
    inventory: &Inventory,
    context: &HoldingsContext,
    valuation: Option<&HoldingsValuation>,
    limits: HoldingsLimits,
) -> Result<(), HoldingsError> {
    if inventory.open_lots().len() > limits.lots
        || inventory.custody_balances().len() > limits.custody
        || inventory.pending_transfers().len() > limits.pending
        || context.coverage.issues().len() > limits.issues
    {
        return Err(HoldingsError::Limit);
    }
    if inventory
        .cursor()
        .is_some_and(|cursor| cursor.at() > context.as_of)
        || inventory
            .pending_transfers()
            .any(|pending| pending.plan().arrival().key().at() <= context.as_of)
    {
        return Err(HoldingsError::Cutoff);
    }
    if let Some(valuation) = valuation {
        validate_valuation(inventory, context, valuation)?;
    }
    Ok(())
}

fn validate_valuation(
    inventory: &Inventory,
    context: &HoldingsContext,
    valuation: &HoldingsValuation,
) -> Result<(), HoldingsError> {
    if &valuation.scope != inventory.scope()
        || valuation.total.precision() != inventory.scope().basis_precision()
    {
        return Err(HoldingsError::Scope);
    }
    let quantity = inventory.totals().quantity;
    if valuation.quantity != quantity
        || valuation.as_of != context.as_of
        || valuation.snapshot != context.snapshot
        || (quantity.value().is_zero() && !valuation.total.value().is_zero())
    {
        return Err(HoldingsError::Valuation);
    }
    Ok(())
}

struct PoolValuationAllocator<'a> {
    valuation: Option<&'a HoldingsValuation>,
    total_quantity: Amount,
    cumulative_quantity: Amount,
    allocated_value: Amount,
}

impl PoolValuationAllocator<'_> {
    fn advance_quantity(&mut self, quantity: Amount) -> Result<(), HoldingsError> {
        self.cumulative_quantity = self.cumulative_quantity.checked_add(quantity)?;
        Ok(())
    }

    fn allocate_next(&mut self) -> Result<Option<Amount>, HoldingsError> {
        let Some(valuation) = self.valuation else {
            return Ok(None);
        };
        let (through, _) = valuation
            .total
            .split_proportional_floor(self.cumulative_quantity, self.total_quantity)?;
        let value = through.checked_sub(self.allocated_value)?;
        self.allocated_value = through;
        Ok(Some(value))
    }
}

fn project_open_lots(
    inventory: &Inventory,
    allocator: &mut PoolValuationAllocator<'_>,
    zero: Amount,
    known_value: &mut Amount,
    totals: &mut HoldingsTotals,
) -> Result<Vec<HoldingRow>, HoldingsError> {
    let mut rows = Vec::with_capacity(inventory.open_lots().len());
    for lot in inventory.open_lots() {
        let quantity = lot.remaining_quantity();
        allocator.advance_quantity(quantity)?;
        let basis = lot.remaining_basis()?;
        let value = allocator.allocate_next()?;
        let gain = project_lot_gain(&basis, value, quantity, zero, known_value, totals)?;
        rows.push(HoldingRow {
            lot: lot.clone(),
            basis,
            value,
            gain,
        });
    }
    Ok(rows)
}

fn project_lot_gain(
    basis: &Basis,
    value: Option<Amount>,
    quantity: Amount,
    zero: Amount,
    known_value: &mut Amount,
    totals: &mut HoldingsTotals,
) -> Result<Option<HoldingGain>, HoldingsError> {
    match (basis, value) {
        (Basis::Known(basis), Some(value)) => {
            *known_value = known_value.checked_add(value)?;
            totals.known_gain_quantity = totals.known_gain_quantity.checked_add(quantity)?;
            Ok(Some(HoldingGain::difference(value, *basis)?))
        }
        (Basis::Unknown { .. }, Some(value)) => {
            totals.unknown_basis_value = Some(
                totals
                    .unknown_basis_value
                    .unwrap_or(zero)
                    .checked_add(value)?,
            );
            Ok(None)
        }
        (_, None) => Ok(None),
    }
}
