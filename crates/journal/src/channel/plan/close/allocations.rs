#![doc = "Postings for channel close value allocations."]
use super::ClosePartyContext;
use super::{
    AccountRole, ChannelPlanError, ChannelReviewReason, CloseAggregateIdentity, CloseAllocation,
    ClosePostings, EntrySide, OwnedOutput, PartyTotals, add, append_funded_claim,
    append_owned_output, close_aggregate_line_stem, close_fee_line_stem, intent, sats_to_msats,
};
use crate::channel::OutputDisposition;

pub(super) fn append_allocation(
    context: &ClosePartyContext<'_>,
    parties: super::super::PartyPair<'_, crate::channel::CloseParty>,
    _output_facts: &[(&OutputDisposition, &crate::bitcoin::OutputFact)],
    allocation: &CloseAllocation,
    totals: &mut PartyTotals,
    postings: &mut ClosePostings,
) -> Result<Option<ChannelReviewReason>, ChannelPlanError> {
    let party = context.party;
    let source_lightning_wallet = party.party.lightning_wallet();
    match allocation {
        CloseAllocation::WalletOutput { vout } => {
            if let Some(review) =
                append_owned(context, OwnedOutput::Wallet, *vout, totals, postings)?
            {
                return Ok(Some(review));
            }
        }
        CloseAllocation::ExternalOutput { .. }
        | CloseAllocation::PendingIncomingClaimOutput { .. } => {}
        CloseAllocation::UnspendableOutput { vout } => {
            if let Some(review) =
                append_owned(context, OwnedOutput::Unspendable, *vout, totals, postings)?
            {
                return Ok(Some(review));
            }
        }
        CloseAllocation::ClaimOutput { vout } => {
            if let Some(review) =
                append_owned(context, OwnedOutput::Claim, *vout, totals, postings)?
            {
                return Ok(Some(review));
            }
        }
        CloseAllocation::ConditionalClaimOutput { vout, beneficiary } => {
            let output = OwnedOutput::ConditionalClaim {
                beneficiary: *beneficiary,
            };
            if let Some(review) = append_owned(context, output, *vout, totals, postings)? {
                return Ok(Some(review));
            }
        }
        CloseAllocation::FundedClaimOutput { vout, beneficiary } => {
            let Some(amount_sats) = output_amount(context, *vout) else {
                return Ok(Some(output_mismatch(context, *vout)));
            };
            append_funded_claim(
                context,
                parties,
                *vout,
                *beneficiary,
                amount_sats,
                totals,
                postings,
            )?;
        }
        CloseAllocation::SharedClaimOutputContribution { .. }
        | CloseAllocation::MinerFee { .. }
        | CloseAllocation::OmittedOutputFee { .. }
        | CloseAllocation::RoundingLoss { .. }
        | CloseAllocation::DustLoss { .. } => {
            append_value_allocation(
                allocation,
                source_lightning_wallet.is_none(),
                totals,
                postings,
            )?;
        }
    }
    Ok(None)
}

fn append_owned(
    context: &ClosePartyContext<'_>,
    output: OwnedOutput,
    vout: u32,
    totals: &mut PartyTotals,
    postings: &mut ClosePostings,
) -> Result<Option<ChannelReviewReason>, ChannelPlanError> {
    let Some(amount_sats) = output_amount(context, vout) else {
        return Ok(Some(output_mismatch(context, vout)));
    };
    append_owned_output(context, output, vout, amount_sats, totals, postings)?;
    Ok(None)
}

fn append_value_allocation(
    allocation: &CloseAllocation,
    external_source: bool,
    totals: &mut PartyTotals,
    postings: &mut ClosePostings,
) -> Result<(), ChannelPlanError> {
    match allocation {
        CloseAllocation::SharedClaimOutputContribution {
            vout,
            beneficiary,
            amount_msats,
        } => {
            totals.regular = add(totals.regular, *amount_msats, "shared claim contribution")?;
            let (total_msats, external_msats) = postings
                .shared_claim_funding
                .entry((*vout, *beneficiary))
                .or_default();
            *total_msats = add(*total_msats, *amount_msats, "shared claim contributions")?;
            if external_source {
                *external_msats = add(
                    *external_msats,
                    *amount_msats,
                    "external shared claim contributions",
                )?;
            }
        }
        CloseAllocation::MinerFee { amount_sats }
        | CloseAllocation::OmittedOutputFee { amount_sats } => {
            let amount_msats = sats_to_msats(*amount_sats)?;
            totals.regular = add(totals.regular, amount_msats, "close regular value")?;
            totals.miner_fee = add(totals.miner_fee, amount_msats, "close miner fee")?;
        }
        CloseAllocation::RoundingLoss { amount_msats } => {
            totals.rounding = add(totals.rounding, *amount_msats, "close rounding loss")?;
            totals.subsatoshi_burn = add(
                totals.subsatoshi_burn,
                *amount_msats,
                "close sub-satoshi burn",
            )?;
        }
        CloseAllocation::DustLoss { amount_sats } => {
            let amount_msats = sats_to_msats(*amount_sats)?;
            totals.rounding = add(totals.rounding, amount_msats, "close dust loss")?;
            totals.dust_burn = add(totals.dust_burn, amount_msats, "close dust burn")?;
        }
        CloseAllocation::WalletOutput { .. }
        | CloseAllocation::ExternalOutput { .. }
        | CloseAllocation::PendingIncomingClaimOutput { .. }
        | CloseAllocation::UnspendableOutput { .. }
        | CloseAllocation::ClaimOutput { .. }
        | CloseAllocation::ConditionalClaimOutput { .. }
        | CloseAllocation::FundedClaimOutput { .. } => {}
    }
    Ok(())
}

fn output_amount(context: &ClosePartyContext<'_>, vout: u32) -> Option<u64> {
    context
        .close
        .transaction
        .output_fact(vout)
        .map(|(_, fact)| fact.amount_sats())
}

fn output_mismatch(context: &ClosePartyContext<'_>, vout: u32) -> ChannelReviewReason {
    ChannelReviewReason::CloseOutputMismatch {
        channel_id: context.close.channel_id.clone(),
        side: context.party.side,
        vout,
    }
}
pub(super) fn append_party_totals(
    context: &ClosePartyContext<'_>,
    totals: &PartyTotals,
    postings: &mut ClosePostings,
) -> Result<(), ChannelPlanError> {
    let close = context.close;
    let party = context.party;
    let asset = context.asset;
    let source_lightning_wallet = party.party.lightning_wallet();
    if let Some(lightning_wallet) = source_lightning_wallet {
        if totals.miner_fee > 0 {
            postings.regular_postings.push(intent(
                format!(
                    "{}:expense",
                    close_fee_line_stem(&close.channel_id, party.side, lightning_wallet)
                ),
                context.in_channel(lightning_wallet),
                asset,
                EntrySide::Debit,
                totals.miner_fee,
                AccountRole::Fee,
            )?);
        }
        if totals.subsatoshi_burn > 0 {
            postings.rounding_postings.push(intent(
                close_aggregate_line_stem(
                    &close.channel_id,
                    party.side,
                    lightning_wallet,
                    CloseAggregateIdentity::RoundingFee,
                ),
                context.in_channel(lightning_wallet),
                asset,
                EntrySide::Debit,
                totals.subsatoshi_burn,
                AccountRole::Fee,
            )?);
        }
        if totals.dust_burn > 0 {
            postings.rounding_postings.push(intent(
                close_aggregate_line_stem(
                    &close.channel_id,
                    party.side,
                    lightning_wallet,
                    CloseAggregateIdentity::DustFee,
                ),
                context.in_channel(lightning_wallet),
                asset,
                EntrySide::Debit,
                totals.dust_burn,
                AccountRole::Fee,
            )?);
        }
        if totals.regular > 0 {
            postings.regular_postings.push(intent(
                close_aggregate_line_stem(
                    &close.channel_id,
                    party.side,
                    lightning_wallet,
                    CloseAggregateIdentity::LightningClose,
                ),
                context.in_channel(lightning_wallet),
                asset,
                EntrySide::Credit,
                totals.regular,
                AccountRole::LightningAsset,
            )?);
        }
        if totals.rounding > 0 {
            postings.rounding_postings.push(intent(
                close_aggregate_line_stem(
                    &close.channel_id,
                    party.side,
                    lightning_wallet,
                    CloseAggregateIdentity::LightningRounding,
                ),
                context.in_channel(lightning_wallet),
                asset,
                EntrySide::Credit,
                totals.rounding,
                AccountRole::LightningAsset,
            )?);
        }
    }
    Ok(())
}
