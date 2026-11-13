#![doc = "Collection and validation of claims shared between close parties."]
use super::{
    BTreeMap, ChannelClose, ChannelReviewReason, CloseAllocation, CloseKind, OutputRole, PartySide,
    Validation, add, sats_to_msats,
};
use crate::channel::CloseParty;

pub(super) fn collect_shared(
    close: &ChannelClose,
    shared_claim_allocations: &mut BTreeMap<u32, (PartySide, u64)>,
) -> Validation {
    for party in &close.parties {
        for allocation in &party.allocations {
            let CloseAllocation::SharedClaimOutputContribution {
                vout,
                beneficiary,
                amount_msats,
            } = allocation
            else {
                continue;
            };
            if shared_claim_allocations
                .get(vout)
                .is_some_and(|(prior_beneficiary, _)| prior_beneficiary != beneficiary)
            {
                return Ok(Some(ChannelReviewReason::CloseOutputMismatch {
                    channel_id: close.channel_id.clone(),
                    side: party.side,
                    vout: *vout,
                }));
            }
            let (_, total_msats) = shared_claim_allocations
                .entry(*vout)
                .or_insert((*beneficiary, 0));
            *total_msats = add(*total_msats, *amount_msats, "shared claim contributions")?;
        }
    }
    Ok(None)
}

pub(super) fn validate_shared(
    close: &ChannelClose,
    parties: super::super::PartyPair<'_, CloseParty>,
    shared_claim_allocations: &BTreeMap<u32, (PartySide, u64)>,
) -> Validation {
    for (&vout, &(beneficiary, allocated_msats)) in shared_claim_allocations {
        let beneficiary_owner = parties.get(beneficiary).party.lightning_wallet();
        let Some((output, fact)) = close.transaction.output_fact(vout) else {
            return Ok(Some(ChannelReviewReason::CloseOutputMismatch {
                channel_id: close.channel_id.clone(),
                side: beneficiary,
                vout,
            }));
        };
        let expected_msats = sats_to_msats(fact.amount_sats())?;
        let valid = matches!(
            close.kind,
            CloseKind::Commitment { .. } | CloseKind::RevokedCommitment { .. }
        ) && close.transaction.transaction().provenance().version() == 3
            && expected_msats <= 240_000
            && beneficiary_owner.is_some()
            && matches!(
                &output.role,
                OutputRole::Claim {
                    channel_id,
                    owner,
                    kind: crate::channel::ClaimKind::SharedAnchor,
                    settlement_link: None,
                    accounting: crate::channel::ClaimAccounting::Recognized,
                } if channel_id == &close.channel_id && Some(*owner) == beneficiary_owner
            );
        if !valid {
            return Ok(Some(ChannelReviewReason::CloseOutputMismatch {
                channel_id: close.channel_id.clone(),
                side: beneficiary,
                vout,
            }));
        }
        if allocated_msats != expected_msats {
            return Ok(Some(ChannelReviewReason::SharedClaimAllocationMismatch {
                channel_id: close.channel_id.clone(),
                vout,
                expected_msats,
                actual_msats: allocated_msats,
            }));
        }
    }
    Ok(None)
}
