#![doc = "Validation of channel funding identity, contributions and opening balances."]
use super::{
    BTreeMap, BTreeSet, ChannelParty, ChannelPlanError, ChannelReviewReason, ChannelTransaction,
    ConnectionId, FeeSource, FeeTreatment, FundingChannel, InputDisposition, InputRole, OutputRole,
    PartyPair, add, add_signed, checked_sum, compare_wallet_nets, negative_sats, sats_to_msats,
    validate_two_sides, whole_fee_sats,
};

pub(super) fn validate_funding_channel<'a>(
    transaction: &ChannelTransaction,
    channel: &'a FundingChannel,
) -> Result<Result<PartyPair<'a, super::super::FundingParty>, ChannelReviewReason>, ChannelPlanError>
{
    let parties = match validate_funding_identity(transaction, channel) {
        Ok(parties) => parties,
        Err(review) => return Ok(Err(review)),
    };
    if let Some(review) = validate_funding_contributions(channel)? {
        return Ok(Err(review));
    }
    if let Some(review) = validate_opening_balances(channel)? {
        return Ok(Err(review));
    }
    Ok(Ok(parties))
}

fn validate_funding_identity<'a>(
    transaction: &ChannelTransaction,
    channel: &'a FundingChannel,
) -> Result<PartyPair<'a, super::super::FundingParty>, ChannelReviewReason> {
    let Some(parties) = validate_two_sides(&channel.parties, |party| party.side) else {
        return Err(ChannelReviewReason::InvalidParties {
            channel_id: channel.channel_id.clone(),
        });
    };
    if let Some(party) = channel
        .parties
        .iter()
        .find(|party| party.party == ChannelParty::Unknown)
    {
        return Err(ChannelReviewReason::UnknownParty {
            channel_id: channel.channel_id.clone(),
            side: party.side,
        });
    }
    let expected_role = OutputRole::Funding(channel.channel_id.clone());
    let Some((output, output_fact)) = transaction
        .outputs_with_facts()
        .find(|(output, _)| output.vout == channel.funding_outpoint.vout)
    else {
        return Err(ChannelReviewReason::FundingOutputMismatch {
            channel_id: channel.channel_id.clone(),
            expected: channel.funding_outpoint,
        });
    };
    if channel.funding_outpoint.txid != transaction.txid() || output.role != expected_role {
        return Err(ChannelReviewReason::FundingOutputMismatch {
            channel_id: channel.channel_id.clone(),
            expected: channel.funding_outpoint,
        });
    }
    let actual_sats = output_fact.amount_sats();
    if actual_sats != channel.capacity_sats {
        return Err(ChannelReviewReason::FundingAmountMismatch {
            channel_id: channel.channel_id.clone(),
            expected_sats: channel.capacity_sats,
            actual_sats,
        });
    }
    Ok(parties)
}

fn validate_funding_contributions(
    channel: &FundingChannel,
) -> Result<Option<ChannelReviewReason>, ChannelPlanError> {
    let contributions = checked_sum(
        channel.parties.iter().map(|party| party.contribution_sats),
        "funding contributions",
    )?;
    if contributions != channel.capacity_sats {
        return Ok(Some(ChannelReviewReason::ValueMismatch {
            channel_id: channel.channel_id.clone(),
            context: "funding contributions".to_owned(),
            expected_msats: sats_to_msats(channel.capacity_sats)?,
            actual_msats: sats_to_msats(contributions)?,
        }));
    }
    for push in &channel.pushes {
        if push.from == push.to || push.amount_msats == 0 {
            return Ok(Some(ChannelReviewReason::ValueMismatch {
                channel_id: channel.channel_id.clone(),
                context: "opening push".to_owned(),
                expected_msats: 1,
                actual_msats: 0,
            }));
        }
    }
    Ok(None)
}

fn validate_opening_balances(
    channel: &FundingChannel,
) -> Result<Option<ChannelReviewReason>, ChannelPlanError> {
    for party in &channel.parties {
        let contribution_msats = sats_to_msats(party.contribution_sats)?;
        let incoming = checked_sum(
            channel
                .pushes
                .iter()
                .filter(|push| push.to == party.side)
                .map(|push| push.amount_msats),
            "incoming opening pushes",
        )?;
        let outgoing = checked_sum(
            channel
                .pushes
                .iter()
                .filter(|push| push.from == party.side)
                .map(|push| push.amount_msats),
            "outgoing opening pushes",
        )?;
        let expected = add(contribution_msats, incoming, "opening balance")?;
        if expected.checked_sub(outgoing) != Some(party.opening_balance_msats) {
            return Ok(Some(ChannelReviewReason::ValueMismatch {
                channel_id: channel.channel_id.clone(),
                context: "opening balance after pushes".to_owned(),
                expected_msats: expected.saturating_sub(outgoing),
                actual_msats: party.opening_balance_msats,
            }));
        }
    }
    Ok(None)
}
pub(super) fn validate_funding_batch(
    transaction: &ChannelTransaction,
    channels: &[FundingChannel],
) -> Option<ChannelReviewReason> {
    let expected = channels
        .iter()
        .map(|channel| channel.channel_id.clone())
        .collect::<BTreeSet<_>>();
    if expected.len() != channels.len() {
        return Some(ChannelReviewReason::UnexpectedRole {
            location: "duplicate funding channel id".to_owned(),
        });
    }
    if let Some(input) = transaction.inputs().iter().find(|input| {
        matches!(
            input.role,
            InputRole::Funding(_) | InputRole::Penalty { .. }
        )
    }) {
        return Some(ChannelReviewReason::UnexpectedRole {
            location: format!("funding transaction input {}", input.previous_output),
        });
    }
    if let Some(output) = transaction
        .outputs()
        .iter()
        .find(|output| match &output.role {
            OutputRole::Funding(channel_id) => !expected.contains(channel_id),
            OutputRole::Claim { .. } => true,
            OutputRole::Wallet(_)
            | OutputRole::External
            | OutputRole::Unspendable
            | OutputRole::Unknown => false,
        })
    {
        return Some(ChannelReviewReason::UnexpectedRole {
            location: format!("unallocated funding transaction output {}", output.vout),
        });
    }
    None
}
pub(super) fn validate_open_wallet_nets(
    transaction: &ChannelTransaction,
    channels: &[super::ValidatedFundingChannel<'_>],
    input_amounts: &[(&super::InputDisposition, u64)],
) -> Result<Option<ChannelReviewReason>, ChannelPlanError> {
    let mut expected = BTreeMap::<ConnectionId, i128>::new();
    if transaction
        .fee_allocations()
        .iter()
        .any(|fee| fee.treatment != FeeTreatment::Mining)
    {
        return Ok(Some(ChannelReviewReason::UnexpectedRole {
            location: "funding transaction burn allocation".to_owned(),
        }));
    }
    add_opening_contribution_nets(&mut expected, channels)?;
    if let Some(review) = add_funding_fee_nets(transaction, &mut expected)? {
        return Ok(Some(review));
    }
    if let Some(review) = add_opening_claim_nets(channels, input_amounts, &mut expected)? {
        return Ok(Some(review));
    }
    compare_wallet_nets(transaction, &expected, input_amounts)
}

fn add_opening_contribution_nets(
    expected: &mut BTreeMap<ConnectionId, i128>,
    channels: &[super::ValidatedFundingChannel<'_>],
) -> Result<(), ChannelPlanError> {
    for (channel, parties) in channels {
        for original_party in &channel.parties {
            let party = parties.get(original_party.side);
            if let Some(wallet) = party.party.onchain_wallet() {
                add_signed(expected, wallet, i128::from(party.contribution_sats))?;
            }
        }
    }
    Ok(())
}

fn add_funding_fee_nets(
    transaction: &ChannelTransaction,
    expected: &mut BTreeMap<ConnectionId, i128>,
) -> Result<Option<ChannelReviewReason>, ChannelPlanError> {
    for (allocation_index, allocation) in transaction.fee_allocations().iter().enumerate() {
        match &allocation.source {
            FeeSource::Wallet(wallet) => {
                let Some(amount_sats) = whole_fee_sats(allocation) else {
                    return Ok(Some(ChannelReviewReason::UnexpectedRole {
                        location: "sub-satoshi or burn funding fee allocation".to_owned(),
                    }));
                };
                add_signed(expected, *wallet, i128::from(amount_sats))?;
            }
            FeeSource::External => {}
            FeeSource::Lightning { .. } | FeeSource::Claim { .. } | FeeSource::ClaimOwner(_) => {
                return Ok(Some(ChannelReviewReason::UnexpectedRole {
                    location: "funding transaction fee source".to_owned(),
                }));
            }
            FeeSource::Unknown => {
                return Ok(Some(ChannelReviewReason::UnknownFeePayer {
                    allocation_index,
                }));
            }
        }
    }
    Ok(None)
}

fn add_opening_claim_nets(
    channels: &[super::ValidatedFundingChannel<'_>],
    input_amounts: &[(&InputDisposition, u64)],
    expected: &mut BTreeMap<ConnectionId, i128>,
) -> Result<Option<ChannelReviewReason>, ChannelPlanError> {
    for (input, amount) in input_amounts {
        if let InputRole::Claim {
            owner,
            kind,
            accounting,
            settlement_link,
            ..
        } = &input.role
        {
            if *accounting != super::super::ClaimAccounting::Recognized
                || settlement_link.is_some()
                || !matches!(
                    kind,
                    super::super::ClaimKind::DelayedLocal | super::super::ClaimKind::DelayedRemote
                )
            {
                return Ok(Some(ChannelReviewReason::UnexpectedRole {
                    location: format!("unavailable funding claim {}", input.previous_output),
                }));
            }
            let Some(wallet) = super::opening_claims::claim_wallet(channels, *owner) else {
                return Ok(Some(ChannelReviewReason::UnexpectedRole {
                    location: format!("ambiguous funding claim owner {}", input.previous_output),
                }));
            };
            add_signed(expected, wallet, negative_sats(*amount)?)?;
        }
    }
    Ok(None)
}
