#![doc = "Binding of funding channels to their parties."]
use super::{FundingChannelBinding, FundingFailure, FundingRequest};
use clams_bitcoin::funding::{FundingTerms, VerifiedChannelFunding};
use clams_journal::channel::{FundingChannel, FundingParty, OpeningPush, PartySide};

pub(super) fn channels(
    request: FundingRequest<'_>,
    verified: &[VerifiedChannelFunding],
) -> Result<Vec<FundingChannel>, FundingFailure> {
    if request.channels.len() != verified.len() {
        return Err(FundingFailure::Binding(bitcoin::OutPoint::new(
            request.transaction.compute_txid(),
            0,
        )));
    }
    let mut by_outpoint = std::collections::BTreeMap::new();
    for binding in request.channels {
        if by_outpoint.insert(binding.outpoint, binding).is_some() {
            return Err(FundingFailure::Binding(binding.outpoint));
        }
    }
    verified
        .iter()
        .map(|channel| {
            let outpoint = channel.identity().outpoint();
            let binding = by_outpoint
                .get(&outpoint)
                .copied()
                .ok_or(FundingFailure::Binding(outpoint))?;
            bind_channel(request.network, request.ownership, binding, channel)
        })
        .collect()
}

fn bind_channel(
    network: bitcoin::Network,
    ownership: &clams_bitcoin::OwnershipIndex,
    binding: &FundingChannelBinding,
    channel: &VerifiedChannelFunding,
) -> Result<FundingChannel, FundingFailure> {
    let outpoint = channel.identity().outpoint();
    let mut parties = Vec::with_capacity(2);
    for (index, side) in channel.sides().iter().enumerate() {
        let matches = binding
            .parties
            .iter()
            .filter(|binding| binding.funding_key == side.funding_key())
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            return Err(FundingFailure::Binding(outpoint));
        }
        let party = matches
            .first()
            .ok_or(FundingFailure::Binding(outpoint))?
            .party;
        if let clams_journal::channel::ChannelParty::Owned { onchain_wallet, .. } = party
            && ownership
                .sources()
                .wallets()
                .binary_search(&onchain_wallet)
                .is_err()
        {
            return Err(FundingFailure::Binding(outpoint));
        }
        parties.push(FundingParty {
            side: if index == 0 {
                PartySide::A
            } else {
                PartySide::B
            },
            party,
            contribution_sats: side.contribution_sat(),
            opening_balance_msats: side.opening_balance_msat(),
        });
    }
    let pushes = match channel.terms() {
        FundingTerms::V1 {
            funder, push_msat, ..
        } if *push_msat > 0 => {
            let from_a = channel.sides()[0].funding_key() == *funder;
            vec![OpeningPush {
                from: if from_a { PartySide::A } else { PartySide::B },
                to: if from_a { PartySide::B } else { PartySide::A },
                amount_msats: *push_msat,
                treatment: binding.push_treatment,
            }]
        }
        FundingTerms::V1 { .. } | FundingTerms::V2 { .. } => Vec::new(),
    };
    let capacity_sats = channel
        .sides()
        .iter()
        .try_fold(0_u64, |total, side| {
            total.checked_add(side.contribution_sat())
        })
        .ok_or(FundingFailure::Binding(outpoint))?;
    Ok(FundingChannel {
        channel_id: crate::bitcoin::funding_channel_id(network, outpoint)?,
        funding_outpoint: outpoint,
        capacity_sats,
        parties,
        pushes,
    })
}
