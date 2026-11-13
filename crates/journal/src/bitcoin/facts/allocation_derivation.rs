#![doc = "Derivation of collaborative-transaction value allocations from inputs and outputs."]
use super::{
    BTreeSet, CoinbaseDisposition, CollaborativeAllocation, ConnectionId, FactsError, InputFact,
    LocalValueAllocation, OutputFact, OutputPurpose, OutsideScopeAllocation, Ownership,
    OwnershipScope,
};

#[doc = r" Derives a conserving [`CollaborativeAllocation`] for a single-wallet Bitcoin"]
#[doc = r" movement that co-funds with a *known* external cohort, so a caller (in"]
#[doc = r" particular a wallet synchronizer) need not supply one by hand."]
#[doc = r""]
#[doc = r" This is a **deterministic default policy**, not a claim about the"]
#[doc = r" counterparties' agreement. The transaction alone does not establish how the"]
#[doc = r" miner fee or the provably-unspendable value is shared between the in-scope"]
#[doc = r" wallet and the outside cohort, and this function chooses a neutral, exact"]
#[doc = r" split: fee and burn are apportioned proportionally to each cohort's input"]
#[doc = r" contribution, and the principal crossing the cohort boundary is the residual"]
#[doc = r" once every cohort funds its own outputs and its share of fee/burn, with the"]
#[doc = r" smaller of the two directions set to zero."]
#[doc = r""]
#[doc = r" The residual is never *guessed*: the derivation only fires when an exact"]
#[doc = r" conservation is provable. It returns `None` — leaving the planner to apply"]
#[doc = r" its own route (`ExternalCoInput` review, an ordinary spend, or a receive) —"]
#[doc = r" in any of these cases:"]
#[doc = r""]
#[doc = r" - the transaction is a coinbase or carries a specialized channel value;"]
#[doc = r" - any economically-relevant input or output still has unknown ownership or"]
#[doc = r"   an unknown/`Specialized` purpose;"]
#[doc = r" - there is no in-scope wallet funding an input, or more than one does;"]
#[doc = r" - no outside-scope input with a known positive amount is present (there is"]
#[doc = r"   nothing to allocate); or"]
#[doc = r" - any input amount is unknown, in which case the objective fee cannot be"]
#[doc = r"   established and the planner must not invent a residual for the wallet."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns `Ok(None)` when no allocation applies, including arithmetic overflow, so"]
#[doc = r" the caller falls back to the allocation-free route. Returns [`FactsError`] when"]
#[doc = r" the derived values fail `CollaborativeAllocation` validation."]
pub fn derive_collaborative_allocation(
    inputs: &[InputFact],
    outputs: &[OutputFact],
    coinbase: CoinbaseDisposition,
    scope: &OwnershipScope,
) -> Result<Option<CollaborativeAllocation>, FactsError> {
    let Some(terms) = allocation_terms(inputs, outputs, coinbase, scope) else {
        return Ok(None);
    };
    CollaborativeAllocation::try_new(
        vec![LocalValueAllocation::new(
            terms.owner,
            terms.local_received,
            terms.local_paid,
            terms.local_fee,
            terms.local_burn,
        )],
        vec![],
        OutsideScopeAllocation::new(
            terms.local_paid,
            terms.local_received,
            terms.outside_fee,
            terms.outside_burn,
        ),
    )
    .map(Some)
}

struct AllocationTerms {
    owner: ConnectionId,
    local_paid: u64,
    local_received: u64,
    local_fee: u64,
    local_burn: u64,
    outside_fee: u64,
    outside_burn: u64,
}

fn allocation_terms(
    inputs: &[InputFact],
    outputs: &[OutputFact],
    coinbase: CoinbaseDisposition,
    scope: &OwnershipScope,
) -> Option<AllocationTerms> {
    let owner = eligible_owner_for_allocation(inputs, outputs, coinbase)?;

    let local_inputs =
        sum_where_known(inputs, |input| input.ownership() == Ownership::Owned(owner))?;
    let outside_inputs = sum_where_known(inputs, |input| {
        matches!(input.ownership(), Ownership::OutsideScope)
    })?;
    let local_outputs = sum_outputs_where(outputs, |output| {
        output.purpose() != OutputPurpose::Burn && output.ownership() == Ownership::Owned(owner)
    });
    let outside_outputs = sum_outputs_where(outputs, |output| {
        output.purpose() != OutputPurpose::Burn
            && matches!(output.ownership(), Ownership::OutsideScope)
    });
    let burn_outputs = sum_outputs_where(outputs, |output| output.purpose() == OutputPurpose::Burn);

    let total_inputs = checked_add(local_inputs, outside_inputs)?;
    if total_inputs == 0 {
        return None;
    }
    let total_outputs = checked_add3(local_outputs, outside_outputs, burn_outputs)?;
    let objective_fee = total_inputs.checked_sub(total_outputs)?;

    let local_fee = objective_fee
        .checked_mul(local_inputs)?
        .checked_div(total_inputs)?;
    let outside_fee = objective_fee.checked_sub(local_fee)?;
    let local_burn = burn_outputs
        .checked_mul(local_inputs)?
        .checked_div(total_inputs)?;
    let outside_burn = burn_outputs.checked_sub(local_burn)?;

    let local_uses = checked_add3(local_outputs, local_fee, local_burn)?;
    let (local_paid, local_received) = match local_inputs.checked_sub(local_uses) {
        Some(paid) => (paid, 0),
        None => (0, local_uses.checked_sub(local_inputs)?),
    };

    scope.contains(owner).then_some(AllocationTerms {
        owner,
        local_paid,
        local_received,
        local_fee,
        local_burn,
        outside_fee,
        outside_burn,
    })
}

fn eligible_owner_for_allocation(
    inputs: &[InputFact],
    outputs: &[OutputFact],
    coinbase: CoinbaseDisposition,
) -> Option<super::ConnectionId> {
    if coinbase == CoinbaseDisposition::Coinbase
        || !has_only_ordinary_purposes(inputs, outputs)
        || has_valued_unknown_ownership(inputs, outputs)
    {
        return None;
    }

    let owner = single_local_owner(inputs, outputs)?;

    if !inputs.iter().any(|input| {
        matches!(input.ownership(), Ownership::OutsideScope)
            && input.amount_sats().is_some_and(|value| value > 0)
    }) {
        return None;
    }

    if inputs.iter().any(|input| input.amount_sats().is_none()) {
        return None;
    }

    Some(owner)
}

#[doc = "Whether every input is ordinary and every output is ordinary or a burn."]
fn has_only_ordinary_purposes(inputs: &[InputFact], outputs: &[OutputFact]) -> bool {
    inputs
        .iter()
        .all(|input| matches!(input.purpose(), super::InputPurpose::Ordinary))
        && outputs.iter().all(|output| {
            matches!(
                output.purpose(),
                OutputPurpose::Ordinary | OutputPurpose::Burn
            )
        })
}

#[doc = "Whether any input or output carrying value has unknown ownership."]
fn has_valued_unknown_ownership(inputs: &[InputFact], outputs: &[OutputFact]) -> bool {
    inputs.iter().any(|input| {
        input.amount_sats().is_some_and(|value| value > 0)
            && input.ownership() == Ownership::Unknown
    }) || outputs
        .iter()
        .any(|output| output.amount_sats() > 0 && output.ownership() == Ownership::Unknown)
}

#[doc = "The only local owner across inputs and outputs, or `None` when there is not exactly one."]
fn single_local_owner(inputs: &[InputFact], outputs: &[OutputFact]) -> Option<super::ConnectionId> {
    let mut local_owners = BTreeSet::new();
    for input in inputs {
        if let Ownership::Owned(owner) = input.ownership() {
            local_owners.insert(owner);
        }
    }
    for output in outputs {
        if let Ownership::Owned(owner) = output.ownership() {
            local_owners.insert(owner);
        }
    }
    if local_owners.len() != 1 {
        return None;
    }
    local_owners.into_iter().next()
}

fn sum_where_known<F>(inputs: &[InputFact], keep: F) -> Option<u64>
where
    F: Fn(&InputFact) -> bool,
{
    inputs
        .iter()
        .filter(|input| keep(input))
        .try_fold(0_u64, |total, input| {
            checked_add(total, input.amount_sats()?)
        })
}

fn sum_outputs_where<F>(outputs: &[OutputFact], keep: F) -> u64
where
    F: Fn(&OutputFact) -> bool,
{
    outputs
        .iter()
        .filter(|output| keep(output))
        .fold(0_u64, |total, output| {
            total.saturating_add(output.amount_sats())
        })
}

const fn checked_add(left: u64, right: u64) -> Option<u64> {
    left.checked_add(right)
}

fn checked_add3(a: u64, b: u64, c: u64) -> Option<u64> {
    checked_add(checked_add(a, b)?, c)
}

