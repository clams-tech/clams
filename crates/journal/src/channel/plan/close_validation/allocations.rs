#![doc = "Validation of each party's close allocations against transaction outputs."]
use super::{
    BTreeSet, ChannelClose, ChannelId, ChannelParty, ChannelReviewReason, CloseAllocation,
    ConnectionId, OutputDisposition, OutputRole, PartySide,
};
use crate::channel::{ClaimAccounting, ClaimKind, CloseParty};

pub(super) fn validate_party(
    close: &ChannelClose,
    party: &CloseParty,
    parties: super::super::PartyPair<'_, CloseParty>,
    allocated_outputs: &mut BTreeSet<u32>,
) -> Option<ChannelReviewReason> {
    for allocation in &party.allocations {
        let (CloseAllocation::WalletOutput { vout }
        | CloseAllocation::ExternalOutput { vout }
        | CloseAllocation::ClaimOutput { vout }
        | CloseAllocation::ConditionalClaimOutput { vout, .. }
        | CloseAllocation::FundedClaimOutput { vout, .. }
        | CloseAllocation::PendingIncomingClaimOutput { vout, .. }
        | CloseAllocation::UnspendableOutput { vout }) = allocation
        else {
            continue;
        };
        let Some((output, _)) = close.transaction.output_fact(*vout) else {
            return Some(close_output_mismatch(close, party, *vout));
        };
        if !allocated_outputs.insert(*vout)
            || !valid_output(&close.channel_id, party, parties, allocation, output)
        {
            return Some(close_output_mismatch(close, party, *vout));
        }
    }
    None
}

fn close_output_mismatch(
    close: &ChannelClose,
    party: &CloseParty,
    vout: u32,
) -> ChannelReviewReason {
    ChannelReviewReason::CloseOutputMismatch {
        channel_id: close.channel_id.clone(),
        side: party.side,
        vout,
    }
}

fn valid_output(
    expected_channel_id: &ChannelId,
    party: &CloseParty,
    parties: super::super::PartyPair<'_, CloseParty>,
    allocation: &CloseAllocation,
    output: &OutputDisposition,
) -> bool {
    let owner = party.party.lightning_wallet();
    match allocation {
        CloseAllocation::WalletOutput { .. } => {
            Some(output.role.clone()) == party.party.onchain_wallet().map(OutputRole::Wallet)
        }
        CloseAllocation::ExternalOutput { .. } => {
            party.party == ChannelParty::External && output.role == OutputRole::External
        }
        CloseAllocation::UnspendableOutput { .. } => output.role == OutputRole::Unspendable,
        CloseAllocation::ClaimOutput { .. } => {
            recognized_claim(&output.role, expected_channel_id, owner)
        }
        CloseAllocation::FundedClaimOutput { beneficiary, .. } => {
            match parties.get(*beneficiary).party {
                ChannelParty::Owned {
                    lightning_wallet, ..
                } => recognized_claim(&output.role, expected_channel_id, Some(lightning_wallet)),
                ChannelParty::External => output.role == OutputRole::External,
                ChannelParty::Unknown => false,
            }
        }
        CloseAllocation::ConditionalClaimOutput { beneficiary, .. } => {
            valid_conditional_claim(expected_channel_id, party, parties, *beneficiary, output)
        }
        CloseAllocation::PendingIncomingClaimOutput { beneficiary, .. } => {
            valid_pending_incoming_claim(
                expected_channel_id,
                party,
                parties.get(*beneficiary).party,
                output,
            )
        }
        CloseAllocation::SharedClaimOutputContribution { .. }
        | CloseAllocation::MinerFee { .. }
        | CloseAllocation::RoundingLoss { .. }
        | CloseAllocation::DustLoss { .. }
        | CloseAllocation::OmittedOutputFee { .. } => false,
    }
}

fn valid_conditional_claim(
    expected_channel_id: &ChannelId,
    party: &CloseParty,
    parties: super::super::PartyPair<'_, CloseParty>,
    beneficiary: PartySide,
    output: &OutputDisposition,
) -> bool {
    let owner = party.party.lightning_wallet();
    party.side != beneficiary
        && owner.is_some()
        && parties.get(beneficiary).party.lightning_wallet().is_some()
        && matches!(&output.role, OutputRole::Claim {
            channel_id, owner: claim_owner, kind: ClaimKind::OfferedHtlc,
            settlement_link: Some(_), accounting: ClaimAccounting::Recognized,
        } if channel_id == expected_channel_id && Some(*claim_owner) == owner)
}

fn valid_pending_incoming_claim(
    expected_channel_id: &ChannelId,
    party: &CloseParty,
    beneficiary: ChannelParty,
    output: &OutputDisposition,
) -> bool {
    party.party == ChannelParty::External
        && matches!(beneficiary, ChannelParty::Owned { .. })
        && matches!(&output.role, OutputRole::Claim {
            channel_id, owner, kind: ClaimKind::ReceivedHtlc,
            settlement_link: Some(_), accounting: ClaimAccounting::PendingIncoming,
        } if channel_id == expected_channel_id && Some(*owner) == beneficiary.lightning_wallet())
}

fn recognized_claim(
    role: &OutputRole,
    expected_channel: &ChannelId,
    expected_owner: Option<ConnectionId>,
) -> bool {
    matches!(role, OutputRole::Claim {
        channel_id, owner, kind, accounting: ClaimAccounting::Recognized, ..
    } if channel_id == expected_channel && Some(*owner) == expected_owner && *kind != ClaimKind::SharedAnchor)
}
