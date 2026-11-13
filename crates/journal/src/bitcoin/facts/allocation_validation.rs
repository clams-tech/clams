#![doc = "Validation of local and internal value allocations against transaction totals."]
use crate::serialized_index;

use super::{
    BTreeSet, BitcoinAmount, CoinbaseDisposition, CollaborativeAllocation, ConnectionId,
    FactsError, InputFact, LocalValueAllocation, OutputFact, OutputPurpose, OutsideScopeAllocation,
    Ownership, OwnershipScope, checked_add, checked_sum,
};

pub(in super::super) fn validate_outputs(outputs: &[OutputFact]) -> Result<(), FactsError> {
    let maximum = BitcoinAmount::MAX_MONEY.to_sat();
    let mut total = 0_u64;
    for (index, output) in outputs.iter().enumerate() {
        let expected_vout = serialized_index(index, "output index")?;
        if output.vout != expected_vout {
            return Err(FactsError::InvalidOutputSequence {
                expected_vout,
                actual_vout: output.vout,
            });
        }
        if output.amount_sats > maximum {
            return Err(FactsError::OutputAmountExceedsMaximum {
                vout: output.vout,
                amount_sats: output.amount_sats,
            });
        }
        total = checked_add(total, output.amount_sats, "output total")?;
        if total > maximum {
            return Err(FactsError::TotalExceedsMaximum {
                calculation: "output total".to_owned(),
            });
        }
    }
    Ok(())
}
pub(in super::super) fn validate_allocation(
    inputs: &[InputFact],
    outputs: &[OutputFact],
    coinbase: CoinbaseDisposition,
    scope: &OwnershipScope,
    allocation: &CollaborativeAllocation,
) -> Result<(), FactsError> {
    if coinbase == CoinbaseDisposition::Coinbase {
        return Err(FactsError::CoinbaseAllocation);
    }
    validate_allocation_owners(inputs, outputs, scope, allocation)?;
    validate_wallet_allocations(inputs, outputs, allocation)?;

    let local_inputs = sum_owned_inputs(inputs)?;
    let outside_inputs = sum_outside_scope_inputs(inputs)?;
    let local_outputs = sum_owned_outputs(outputs)?;
    let outside_outputs = sum_outside_scope_outputs(outputs)?;
    let burn_outputs = sum_burn_outputs(outputs)?;
    let objective_fee = objective_fee(local_inputs, outside_inputs, outputs)?;
    let local = LocalAllocationTotals::sum(&allocation.local)?;
    if local.paid != allocation.outside.received || local.received != allocation.outside.paid {
        return Err(FactsError::AllocationPrincipalMismatch);
    }
    validate_local_conservation(local_inputs, local_outputs, &local)?;
    validate_outside_conservation(outside_inputs, outside_outputs, &allocation.outside)?;
    validate_allocated_fee_and_burn(&local, &allocation.outside, objective_fee, burn_outputs)
}
fn objective_fee(
    local_inputs: u64,
    outside_inputs: u64,
    outputs: &[OutputFact],
) -> Result<u64, FactsError> {
    let total_inputs = checked_add(local_inputs, outside_inputs, "input total")?;
    let total_outputs = output_total(outputs)?;
    total_inputs
        .checked_sub(total_outputs)
        .ok_or(FactsError::OutputsExceedInputs {
            total_inputs_sats: total_inputs,
            total_outputs_sats: total_outputs,
        })
}
#[doc = r" Checked sums of every owned wallet's allocated value flows."]
struct LocalAllocationTotals {
    received: u64,
    paid: u64,
    fee: u64,
    burn: u64,
}
impl LocalAllocationTotals {
    fn sum(local: &[LocalValueAllocation]) -> Result<Self, FactsError> {
        let mut totals = Self {
            received: 0,
            paid: 0,
            fee: 0,
            burn: 0,
        };
        for item in local {
            totals.received = checked_add(totals.received, item.received_sats, "local received")?;
            totals.paid = checked_add(totals.paid, item.paid_sats, "local paid")?;
            totals.fee = checked_add(totals.fee, item.fee_sats, "local fee")?;
            totals.burn = checked_add(totals.burn, item.burn_sats, "local burn")?;
        }
        Ok(totals)
    }
}
fn validate_local_conservation(
    local_inputs: u64,
    local_outputs: u64,
    local: &LocalAllocationTotals,
) -> Result<(), FactsError> {
    let local_left = checked_add(local_inputs, local.received, "local sources")?;
    let local_right = checked_sum(
        [local_outputs, local.paid, local.fee, local.burn],
        "local uses",
    )?;
    if local_left != local_right {
        return Err(FactsError::AllocationDoesNotConserve {
            cohort: "local".to_owned(),
        });
    }
    Ok(())
}
fn validate_outside_conservation(
    outside_inputs: u64,
    outside_outputs: u64,
    outside: &OutsideScopeAllocation,
) -> Result<(), FactsError> {
    let outside_left = checked_add(outside_inputs, outside.received, "outside sources")?;
    let outside_right = checked_sum(
        [outside_outputs, outside.paid, outside.fee, outside.burn],
        "outside uses",
    )?;
    if outside_left != outside_right {
        return Err(FactsError::AllocationDoesNotConserve {
            cohort: "outside".to_owned(),
        });
    }
    Ok(())
}
fn validate_allocated_fee_and_burn(
    local: &LocalAllocationTotals,
    outside: &OutsideScopeAllocation,
    objective_fee: u64,
    burn_outputs: u64,
) -> Result<(), FactsError> {
    if checked_add(local.fee, outside.fee, "allocated fee")? != objective_fee {
        return Err(FactsError::AllocationFeeMismatch);
    }
    if checked_add(local.burn, outside.burn, "allocated burn")? != burn_outputs {
        return Err(FactsError::AllocationBurnMismatch);
    }
    Ok(())
}
pub(super) fn validate_allocation_owners(
    inputs: &[InputFact],
    outputs: &[OutputFact],
    scope: &OwnershipScope,
    allocation: &CollaborativeAllocation,
) -> Result<(), FactsError> {
    let participating = inputs
        .iter()
        .filter_map(|input| match input.ownership {
            Ownership::Owned(owner) => Some(owner),
            Ownership::OutsideScope | Ownership::Unknown => None,
        })
        .chain(outputs.iter().filter_map(|output| match output.ownership {
            Ownership::Owned(owner) => Some(owner),
            Ownership::OutsideScope | Ownership::Unknown => None,
        }))
        .collect::<BTreeSet<_>>();
    let allocated = allocation
        .local
        .iter()
        .map(LocalValueAllocation::owner)
        .collect::<BTreeSet<_>>();
    if participating != allocated || allocated.iter().any(|owner| !scope.contains(*owner)) {
        return Err(FactsError::AllocationOwnerSetMismatch);
    }
    if allocation
        .internal
        .iter()
        .any(|transfer| !allocated.contains(&transfer.from) || !allocated.contains(&transfer.to))
    {
        return Err(FactsError::InternalAllocationOwnerMismatch);
    }
    Ok(())
}
pub(super) fn validate_wallet_allocations(
    inputs: &[InputFact],
    outputs: &[OutputFact],
    allocation: &CollaborativeAllocation,
) -> Result<(), FactsError> {
    for item in &allocation.local {
        let owned_inputs = sum_owner_inputs(inputs, item.owner)?;
        let owned_outputs = sum_owner_outputs(outputs, item.owner)?;
        let internal_received = allocation
            .internal
            .iter()
            .filter(|transfer| transfer.to == item.owner)
            .try_fold(0_u64, |total, transfer| {
                checked_add(total, transfer.amount_sats, "wallet internal received")
            })?;
        let internal_paid = allocation
            .internal
            .iter()
            .filter(|transfer| transfer.from == item.owner)
            .try_fold(0_u64, |total, transfer| {
                checked_add(total, transfer.amount_sats, "wallet internal paid")
            })?;
        let sources = checked_sum(
            [owned_inputs, item.received_sats, internal_received],
            "wallet allocation sources",
        )?;
        let uses = checked_sum(
            [
                owned_outputs,
                item.paid_sats,
                item.fee_sats,
                item.burn_sats,
                internal_paid,
            ],
            "wallet allocation uses",
        )?;
        if sources != uses {
            return Err(FactsError::WalletAllocationDoesNotConserve { owner: item.owner });
        }
    }
    Ok(())
}
pub(super) fn known_input_total(inputs: &[InputFact]) -> Result<u64, FactsError> {
    inputs.iter().try_fold(0_u64, |total, input| {
        let value = input
            .amount_sats
            .ok_or_else(|| FactsError::AmountOverflow {
                calculation: "missing transaction-bound input value".to_owned(),
            })?;
        checked_add(total, value, "input total")
    })
}
pub(super) fn output_total(outputs: &[OutputFact]) -> Result<u64, FactsError> {
    outputs.iter().try_fold(0_u64, |total, output| {
        checked_add(total, output.amount_sats, "output total")
    })
}
pub(super) fn sum_owned_inputs(inputs: &[InputFact]) -> Result<u64, FactsError> {
    inputs.iter().try_fold(0_u64, |total, input| {
        if matches!(input.ownership, Ownership::Owned(_)) {
            let value = input
                .amount_sats
                .ok_or_else(|| FactsError::AmountOverflow {
                    calculation: "missing owned input value".to_owned(),
                })?;
            checked_add(total, value, "owned input total")
        } else {
            Ok(total)
        }
    })
}
pub(super) fn sum_owner_inputs(
    inputs: &[InputFact],
    owner: ConnectionId,
) -> Result<u64, FactsError> {
    inputs.iter().try_fold(0_u64, |total, input| {
        if input.ownership == Ownership::Owned(owner) {
            let value = input
                .amount_sats
                .ok_or_else(|| FactsError::AmountOverflow {
                    calculation: "missing wallet input value".to_owned(),
                })?;
            checked_add(total, value, "wallet input total")
        } else {
            Ok(total)
        }
    })
}
pub(super) fn sum_outside_scope_inputs(inputs: &[InputFact]) -> Result<u64, FactsError> {
    inputs.iter().try_fold(0_u64, |total, input| {
        if input.ownership == Ownership::OutsideScope {
            let value = input
                .amount_sats
                .ok_or_else(|| FactsError::AmountOverflow {
                    calculation: "missing outside-scope input value".to_owned(),
                })?;
            checked_add(total, value, "outside input total")
        } else {
            Ok(total)
        }
    })
}
pub(super) fn sum_owned_outputs(outputs: &[OutputFact]) -> Result<u64, FactsError> {
    outputs.iter().try_fold(0_u64, |total, output| {
        if matches!(output.ownership, Ownership::Owned(_)) && output.purpose != OutputPurpose::Burn
        {
            checked_add(total, output.amount_sats, "owned output total")
        } else {
            Ok(total)
        }
    })
}
pub(super) fn sum_owner_outputs(
    outputs: &[OutputFact],
    owner: ConnectionId,
) -> Result<u64, FactsError> {
    outputs.iter().try_fold(0_u64, |total, output| {
        if output.ownership == Ownership::Owned(owner) && output.purpose != OutputPurpose::Burn {
            checked_add(total, output.amount_sats, "wallet output total")
        } else {
            Ok(total)
        }
    })
}
pub(super) fn sum_outside_scope_outputs(outputs: &[OutputFact]) -> Result<u64, FactsError> {
    outputs.iter().try_fold(0_u64, |total, output| {
        if output.ownership == Ownership::OutsideScope && output.purpose != OutputPurpose::Burn {
            checked_add(total, output.amount_sats, "outside output total")
        } else {
            Ok(total)
        }
    })
}
pub(super) fn sum_burn_outputs(outputs: &[OutputFact]) -> Result<u64, FactsError> {
    outputs.iter().try_fold(0_u64, |total, output| {
        if output.purpose == OutputPurpose::Burn {
            checked_add(total, output.amount_sats, "burn output total")
        } else {
            Ok(total)
        }
    })
}
