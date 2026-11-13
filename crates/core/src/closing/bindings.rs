#![doc = "Binding of cooperative closing parties and sides to native evidence."]
use super::{ClosingFailure, ClosingRequest};
use crate::bitcoin::output_at;
use clams_bitcoin::closing::{CloseOmission, CloseSide, VerifiedCooperativeClose};
use clams_journal::channel::{ChannelParty, CloseAllocation, CloseParty, PartySide};

pub(super) fn side(
    evidence: &clams_bitcoin::closing::CooperativeCloseEvidence,
    value: CloseSide,
) -> PartySide {
    let first_is_a = evidence.funding_keys[0].serialize() < evidence.funding_keys[1].serialize();
    if (value == CloseSide::First) == first_is_a {
        PartySide::A
    } else {
        PartySide::B
    }
}

pub(super) fn parties(
    request: ClosingRequest<'_>,
    verified: &VerifiedCooperativeClose,
) -> Result<Vec<CloseParty>, ClosingFailure> {
    let mut parties = Vec::with_capacity(2);
    for (index, allocation) in verified.sides().iter().enumerate() {
        let mut matches = request
            .parties
            .iter()
            .filter(|party| party.funding_key == allocation.funding_key());
        let binding = matches.next().ok_or(ClosingFailure::Binding)?;
        if matches.next().is_some() {
            return Err(ClosingFailure::Binding);
        }
        if let ChannelParty::Owned { onchain_wallet, .. } = binding.party
            && request
                .ownership
                .sources()
                .wallets()
                .binary_search(&onchain_wallet)
                .is_err()
        {
            return Err(ClosingFailure::Binding);
        }
        let mut allocations = Vec::new();
        if let Some(vout) = allocation.output_index() {
            let output = output_at(request.transaction, vout).ok_or(ClosingFailure::Binding)?;
            allocations.push(if output.script_pubkey.is_op_return() {
                CloseAllocation::UnspendableOutput { vout }
            } else {
                match binding.party {
                    ChannelParty::Owned { .. } => CloseAllocation::WalletOutput { vout },
                    ChannelParty::External | ChannelParty::Unknown => {
                        CloseAllocation::ExternalOutput { vout }
                    }
                }
            });
        }
        if allocation.negotiated_fee_sat() > 0 {
            allocations.push(CloseAllocation::MinerFee {
                amount_sats: allocation.negotiated_fee_sat(),
            });
        }
        if allocation.rounding_loss_msat() > 0 {
            allocations.push(CloseAllocation::RoundingLoss {
                amount_msats: allocation.rounding_loss_msat(),
            });
        }
        if allocation.omitted_value_sat() > 0 {
            allocations.push(match allocation.omission() {
                Some(CloseOmission::Dust) => CloseAllocation::DustLoss {
                    amount_sats: allocation.omitted_value_sat(),
                },
                Some(CloseOmission::Voluntary | CloseOmission::OpReturn) => {
                    CloseAllocation::OmittedOutputFee {
                        amount_sats: allocation.omitted_value_sat(),
                    }
                }
                None => return Err(ClosingFailure::Binding),
            });
        }
        parties.push(CloseParty {
            side: side(
                request.protocol,
                if index == 0 {
                    CloseSide::First
                } else {
                    CloseSide::Second
                },
            ),
            party: binding.party,
            allocations,
        });
    }
    Ok(parties)
}
