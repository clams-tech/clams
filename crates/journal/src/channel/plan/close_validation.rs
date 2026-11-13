#![doc = "Validation of channel close facts into review reasons."]
use super::{
    BTreeMap, BTreeSet, ChannelClose, ChannelId, ChannelParty, ChannelPlanError,
    ChannelReviewReason, CloseAllocation, CloseKind, ConnectionId, FeeSource, FeeTreatment,
    InputDisposition, InputRole, OutputDisposition, OutputRole, PartySide, add, sats_to_msats,
    validate_two_sides,
};

type Validation = Result<Option<ChannelReviewReason>, ChannelPlanError>;

mod allocations;
mod fees;
use allocations::validate_party;
pub(super) fn validate_close<'a>(
    close: &'a ChannelClose,
    input_amounts: &[(&InputDisposition, u64)],
    output_facts: &[(&OutputDisposition, &crate::bitcoin::OutputFact)],
) -> Result<
    Result<super::PartyPair<'a, super::super::CloseParty>, ChannelReviewReason>,
    ChannelPlanError,
> {
    let Some(parties) = validate_two_sides(&close.parties, |party| party.side) else {
        return Ok(Err(ChannelReviewReason::InvalidParties {
            channel_id: close.channel_id.clone(),
        }));
    };
    if let Some(party) = close
        .parties
        .iter()
        .find(|party| party.party == ChannelParty::Unknown)
    {
        return Ok(Err(ChannelReviewReason::UnknownParty {
            channel_id: close.channel_id.clone(),
            side: party.side,
        }));
    }
    if let Some(reason) = validate_inputs(close, input_amounts) {
        return Ok(Err(reason));
    }
    if let Some(reason) = validate_cooperative_roles(close, output_facts) {
        return Ok(Err(reason));
    }
    let mut shared_claim_allocations = BTreeMap::new();
    if let Some(reason) = collect_shared(close, &mut shared_claim_allocations)? {
        return Ok(Err(reason));
    }
    if let Some(reason) = validate_shared(close, parties, &shared_claim_allocations)? {
        return Ok(Err(reason));
    }
    if let Some(reason) = validate_fee_payer(close, parties) {
        return Ok(Err(reason));
    }
    let mut allocated_outputs = shared_claim_allocations
        .keys()
        .copied()
        .collect::<BTreeSet<_>>();
    for party in &close.parties {
        if let Some(reason) = validate_party(close, party, parties, &mut allocated_outputs) {
            return Ok(Err(reason));
        }
    }
    if let Some(reason) = fees::validate(close) {
        return Ok(Err(reason));
    }
    if let Some(reason) = validate_exhaustive(output_facts, &allocated_outputs) {
        return Ok(Err(reason));
    }
    Ok(Ok(parties))
}

fn validate_cooperative_roles(
    close: &ChannelClose,
    output_facts: &[(&OutputDisposition, &crate::bitcoin::OutputFact)],
) -> Option<ChannelReviewReason> {
    if matches!(
        close.kind,
        CloseKind::CooperativeLegacy { .. } | CloseKind::CooperativeSimple { .. }
    ) && (close
        .transaction
        .outputs()
        .iter()
        .any(|output| matches!(output.role, OutputRole::Claim { .. }))
        || close.parties.iter().any(|party| {
            party.allocations.iter().any(|allocation| {
                matches!(
                    allocation,
                    CloseAllocation::ClaimOutput { .. }
                        | CloseAllocation::ConditionalClaimOutput { .. }
                        | CloseAllocation::FundedClaimOutput { .. }
                        | CloseAllocation::PendingIncomingClaimOutput { .. }
                        | CloseAllocation::SharedClaimOutputContribution { .. }
                )
            })
        }))
    {
        return Some(ChannelReviewReason::UnexpectedRole {
            location: "cooperative close claim allocation".to_owned(),
        });
    }
    if output_facts.iter().any(|(output, fact)| {
        output.role == OutputRole::Unspendable
            && match close.kind {
                CloseKind::CooperativeLegacy { .. } => true,
                CloseKind::CooperativeSimple { .. } => fact.amount_sats() > 0,
                CloseKind::Commitment { .. } | CloseKind::RevokedCommitment { .. } => false,
            }
    }) {
        return Some(ChannelReviewReason::UnexpectedRole {
            location: "cooperative close unspendable output".to_owned(),
        });
    }
    None
}

fn validate_inputs(
    close: &ChannelClose,
    input_amounts: &[(&InputDisposition, u64)],
) -> Option<ChannelReviewReason> {
    if close.transaction.inputs().len() != 1
        || !close.transaction.inputs().iter().any(|input| {
            input.previous_output == close.funding_outpoint
                && input.role == InputRole::Funding(close.channel_id.clone())
        })
    {
        return Some(ChannelReviewReason::FundingInputMismatch {
            channel_id: close.channel_id.clone(),
            expected: close.funding_outpoint,
        });
    }
    let Some(actual_capacity) =
        super::accounting::input_amount(input_amounts, close.funding_outpoint)
    else {
        return Some(ChannelReviewReason::MissingInputAmount {
            previous_output: close.funding_outpoint,
        });
    };
    if actual_capacity != close.capacity_sats {
        return Some(ChannelReviewReason::FundingAmountMismatch {
            channel_id: close.channel_id.clone(),
            expected_sats: close.capacity_sats,
            actual_sats: actual_capacity,
        });
    }
    None
}

fn validate_fee_payer(
    close: &ChannelClose,
    parties: super::PartyPair<'_, super::super::CloseParty>,
) -> Option<ChannelReviewReason> {
    let expected_fee_side = match close.kind {
        CloseKind::CooperativeLegacy { funder }
        | CloseKind::Commitment { funder, .. }
        | CloseKind::RevokedCommitment { funder, .. } => funder,
        CloseKind::CooperativeSimple { closer } => closer,
    };
    let expected_fee_owner = parties.get(expected_fee_side).party.lightning_wallet();
    for allocation in close.transaction.fee_allocations() {
        match &allocation.source {
            FeeSource::Lightning { channel_id, owner } if channel_id == &close.channel_id => {
                if allocation.treatment == FeeTreatment::Mining
                    && expected_fee_owner != Some(*owner)
                {
                    return Some(ChannelReviewReason::ProtocolFeePayerMismatch {
                        channel_id: close.channel_id.clone(),
                        expected: expected_fee_side,
                        actual_owner: *owner,
                    });
                }
            }
            FeeSource::External
                if expected_fee_owner.is_none() || allocation.treatment == FeeTreatment::Burn => {}
            FeeSource::External => {
                return Some(ChannelReviewReason::UnexpectedRole {
                    location: "external close fee for an owned protocol payer".to_owned(),
                });
            }
            FeeSource::Wallet(_)
            | FeeSource::ClaimOwner(_)
            | FeeSource::Claim { .. }
            | FeeSource::Lightning { .. }
            | FeeSource::Unknown => {
                return Some(ChannelReviewReason::UnexpectedRole {
                    location: "close transaction fee source".to_owned(),
                });
            }
        }
    }

    None
}

fn validate_exhaustive(
    output_facts: &[(&OutputDisposition, &crate::bitcoin::OutputFact)],
    allocated_outputs: &BTreeSet<u32>,
) -> Option<ChannelReviewReason> {
    for (output, fact) in output_facts {
        if matches!(output.role, OutputRole::Funding(_)) {
            return Some(ChannelReviewReason::UnexpectedRole {
                location: format!("close transaction funding output {}", output.vout),
            });
        }
        let needs_allocation = fact.amount_sats() > 0
            && matches!(
                output.role,
                OutputRole::Wallet(_)
                    | OutputRole::Claim { .. }
                    | OutputRole::External
                    | OutputRole::Unspendable
            );
        if needs_allocation && !allocated_outputs.contains(&output.vout) {
            return Some(ChannelReviewReason::CloseOutputAllocationMismatch { vout: output.vout });
        }
    }
    None
}

mod shared;
use shared::{collect_shared, validate_shared};
