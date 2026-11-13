#![doc = "Participants of a Liquid transaction: owners, senders and receivers."]
use super::{
    BTreeSet, ConnectionId, LiquidAllocation, LiquidConfirmation, LiquidOwnership,
    LiquidPlanOutcome, LiquidPlanningFacts, LiquidReviewReason, OutputValue,
};

pub(super) struct Participants {
    pub(super) funding_wallets: BTreeSet<ConnectionId>,
    pub(super) local_wallets: BTreeSet<ConnectionId>,
    pub(super) owned_output_wallets: BTreeSet<ConnectionId>,
    pub(super) has_external_funding: bool,
    pub(super) has_owned_issuance: bool,
    pub(super) confirmation: LiquidConfirmation,
}
pub(super) fn participants(
    transaction: &LiquidPlanningFacts,
    allocation: Option<&LiquidAllocation>,
) -> Result<Participants, LiquidPlanOutcome> {
    if has_unvalued_owned_amount(transaction) {
        return Err(LiquidPlanOutcome::NeedsReview(
            LiquidReviewReason::MissingOpening,
        ));
    }

    let owned_input_wallets = transaction
        .inputs
        .iter()
        .filter_map(|input| valued_owner(input.ownership, input.value))
        .collect::<BTreeSet<_>>();
    let owned_output_wallets = transaction
        .outputs
        .iter()
        .filter_map(|output| valued_owner(output.ownership, output.value))
        .collect::<BTreeSet<_>>();
    let has_owned_issuance = has_owned_issuance(transaction);
    if has_unknown_ownership(transaction) {
        return Err(LiquidPlanOutcome::NeedsReview(
            LiquidReviewReason::UnknownOwnership,
        ));
    }
    if owned_input_wallets.is_empty() && owned_output_wallets.is_empty() && !has_owned_issuance {
        return Err(LiquidPlanOutcome::NoWalletValue);
    }

    let Some(confirmation) = transaction.confirmation else {
        return Err(LiquidPlanOutcome::NeedsReview(
            LiquidReviewReason::Unconfirmed,
        ));
    };

    let funding_wallets = owned_input_wallets;
    let has_external_funding = has_external_funding(transaction);
    let collaborative =
        funding_wallets.len() > 1 || (!funding_wallets.is_empty() && has_external_funding);
    if collaborative && allocation.is_none() {
        return Err(LiquidPlanOutcome::NeedsReview(
            LiquidReviewReason::AllocationRequired,
        ));
    }

    let mut local_wallets = funding_wallets.clone();
    local_wallets.extend(owned_output_wallets.iter().copied());
    Ok(Participants {
        funding_wallets,
        local_wallets,
        owned_output_wallets,
        has_external_funding,
        has_owned_issuance,
        confirmation,
    })
}
#[doc = r" The owning wallet of a locally owned amount with positive value."]
fn valued_owner(ownership: LiquidOwnership, value: Option<OutputValue>) -> Option<ConnectionId> {
    match (ownership, value) {
        (LiquidOwnership::Owned(wallet), Some(value)) if value.atoms > 0 => Some(wallet),
        _ => None,
    }
}
fn has_unvalued_owned_amount(transaction: &LiquidPlanningFacts) -> bool {
    transaction
        .inputs
        .iter()
        .any(|input| matches!(input.ownership, LiquidOwnership::Owned(_)) && input.value.is_none())
        || transaction.outputs.iter().any(|output| {
            matches!(output.ownership, LiquidOwnership::Owned(_)) && output.value.is_none()
        })
        || transaction.inputs.iter().any(|input| {
            matches!(input.ownership, LiquidOwnership::Owned(_))
                && input.issued.iter().any(Option::is_none)
        })
}
fn has_owned_issuance(transaction: &LiquidPlanningFacts) -> bool {
    transaction.inputs.iter().any(|input| {
        matches!(input.ownership, LiquidOwnership::Owned(_))
            && input
                .issued
                .iter()
                .any(|issued| issued.is_some_and(|value| value.atoms > 0))
    })
}
fn has_unknown_ownership(transaction: &LiquidPlanningFacts) -> bool {
    transaction.inputs.iter().any(|input| {
        input.ownership == LiquidOwnership::Unknown
            && input.value.is_none_or(|value| value.atoms > 0)
    }) || transaction.outputs.iter().any(|output| {
        output.ownership == LiquidOwnership::Unknown
            && output.value.is_none_or(|value| value.atoms > 0)
    })
}
fn has_external_funding(transaction: &LiquidPlanningFacts) -> bool {
    transaction.inputs.iter().any(|input| {
        !input.pegin
            && input.ownership == LiquidOwnership::External
            && input.value.is_none_or(|value| value.atoms > 0)
    })
}
pub(super) fn classify_activity(
    transaction: &LiquidPlanningFacts,
    allocation: Option<&LiquidAllocation>,
    funding_wallets: &BTreeSet<ConnectionId>,
    owned_output_wallets: &BTreeSet<ConnectionId>,
    has_owned_issuance: bool,
) -> super::super::activity::LiquidActivity {
    if transaction.inputs.iter().any(|input| input.pegin)
        || transaction.outputs.iter().any(|output| output.pegout)
    {
        return super::super::activity::LiquidActivity::Peg;
    }
    let external_principal = allocation.map_or_else(
        || {
            transaction.outputs.iter().any(|output| {
                !output.fee
                    && !output.pegout
                    && (output.burn || output.ownership == LiquidOwnership::External)
                    && output.value.is_none_or(|value| value.atoms > 0)
            })
        },
        |allocation| !allocation.counterparties.is_empty() || !allocation.burns.is_empty(),
    );
    let internal_transfer = allocation.map_or_else(
        || {
            owned_output_wallets
                .iter()
                .any(|wallet| !funding_wallets.contains(wallet))
        },
        |allocation| !allocation.transfers.is_empty(),
    );
    if has_owned_issuance {
        super::super::activity::LiquidActivity::Issuance
    } else if funding_wallets.is_empty() {
        super::super::activity::LiquidActivity::Receive
    } else if external_principal {
        super::super::activity::LiquidActivity::Send
    } else if internal_transfer {
        super::super::activity::LiquidActivity::Transfer
    } else {
        super::super::activity::LiquidActivity::Consolidation
    }
}
