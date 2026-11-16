#![doc = "Preparation of validated channels for a funding plan."]
use super::super::{
    AccountRole, AssetId, ChannelParty, ChannelPlanError, ChannelPlanOutcome, ChannelReviewReason,
    ChannelSkipReason, ChannelTransaction, EntrySide, FundingChannel, InputDisposition, InputRole,
    LifecycleJournal, add_open_fee_postings, intent, journal_value, plan, plan_pushes, preflight,
    sats_to_msats, validate_funding_batch, validate_funding_channel, validate_open_wallet_nets,
};

type ValidatedFundingChannel<'a> = super::super::ValidatedFundingChannel<'a>;

pub(super) enum Preparation<'a> {
    Review(ChannelReviewReason),
    Ready(FundingPreparation<'a>),
}

pub(super) struct FundingPreparation<'a> {
    channels: Vec<ValidatedFundingChannel<'a>>,
    inputs: Vec<(&'a InputDisposition, u64)>,
    timestamp: clams_ledger::DateTime<clams_ledger::Utc>,
    has_claims: bool,
}

pub(super) fn prepare<'a>(
    transaction: &'a ChannelTransaction,
    channels: &'a [FundingChannel],
    node_timestamp: Option<clams_ledger::DateTime<clams_ledger::Utc>>,
) -> Result<Preparation<'a>, ChannelPlanError> {
    let preflight = match preflight(transaction, node_timestamp.is_none()) {
        Ok(preflight) => preflight,
        Err(review) => return Ok(Preparation::Review(review)),
    };
    if let Some(review) = validate_funding_batch(transaction, channels) {
        return Ok(Preparation::Review(review));
    }
    let validated_channels = match validate_channels(transaction, channels)? {
        Ok(channels) => channels,
        Err(review) => return Ok(Preparation::Review(review)),
    };
    if let Some(review) =
        validate_open_wallet_nets(transaction, &validated_channels, &preflight.inputs)?
    {
        return Ok(Preparation::Review(review));
    }
    let has_claims = transaction
        .inputs()
        .iter()
        .any(|input| matches!(input.role, InputRole::Claim { .. }));
    let Some(timestamp) = node_timestamp.or(preflight.timestamp) else {
        return Ok(Preparation::Review(ChannelReviewReason::Unconfirmed));
    };
    Ok(Preparation::Ready(FundingPreparation {
        channels: validated_channels,
        inputs: preflight.inputs,
        timestamp,
        has_claims,
    }))
}

fn validate_channels<'a>(
    transaction: &ChannelTransaction,
    channels: &'a [FundingChannel],
) -> Result<Result<Vec<ValidatedFundingChannel<'a>>, ChannelReviewReason>, ChannelPlanError> {
    let mut validated = Vec::with_capacity(channels.len());
    for channel in channels {
        match validate_funding_channel(transaction, channel)? {
            Ok(parties) => validated.push((channel, parties)),
            Err(review) => return Ok(Err(review)),
        }
    }
    Ok(Ok(validated))
}

pub(super) fn compose(
    transaction: &ChannelTransaction,
    preparation: &FundingPreparation<'_>,
    asset: AssetId,
) -> Result<ChannelPlanOutcome, ChannelPlanError> {
    let open_postings = opening_postings(transaction, preparation, asset)?;
    let mut plans = Vec::new();
    if let Some(open_plan) = opening_plan(transaction, preparation, open_postings)? {
        plans.push(open_plan);
    }
    plans.extend(plan_pushes(
        transaction,
        &preparation.channels,
        asset,
        preparation.timestamp,
    )?);
    if plans.is_empty() {
        Ok(ChannelPlanOutcome::Skipped(ChannelSkipReason::NoOwnedValue))
    } else {
        Ok(ChannelPlanOutcome::Planned(plans))
    }
}

fn opening_postings(
    transaction: &ChannelTransaction,
    preparation: &FundingPreparation<'_>,
    asset: AssetId,
) -> Result<Vec<super::super::ChannelPosting>, ChannelPlanError> {
    let mut postings = Vec::new();
    for (channel, parties) in &preparation.channels {
        for original_party in &channel.parties {
            let party = parties.get(original_party.side);
            append_contribution_postings(
                &mut postings,
                channel,
                party,
                preparation.has_claims,
                asset,
            )?;
        }
    }
    append_claim_custody_or_fees(transaction, preparation, asset, &mut postings)?;
    Ok(postings)
}

fn append_claim_custody_or_fees(
    transaction: &ChannelTransaction,
    preparation: &FundingPreparation<'_>,
    asset: AssetId,
    postings: &mut Vec<super::super::ChannelPosting>,
) -> Result<(), ChannelPlanError> {
    if preparation.has_claims {
        super::super::opening_claims::post_custody(
            transaction,
            asset,
            postings,
            &preparation.inputs,
        )?;
    } else {
        add_open_fee_postings(transaction, asset, postings)?;
    }
    Ok(())
}

fn opening_plan(
    transaction: &ChannelTransaction,
    preparation: &FundingPreparation<'_>,
    postings: Vec<super::super::ChannelPosting>,
) -> Result<Option<super::super::JournalPlan>, ChannelPlanError> {
    if postings.is_empty() {
        Ok(None)
    } else {
        Ok(Some(plan(
            journal_value(transaction, LifecycleJournal::Open),
            preparation.timestamp,
            crate::ChannelActivityKind::Open,
            postings,
        )?))
    }
}

fn append_contribution_postings(
    postings: &mut Vec<super::super::ChannelPosting>,
    channel: &FundingChannel,
    party: &super::super::FundingParty,
    has_claims: bool,
    asset: AssetId,
) -> Result<(), ChannelPlanError> {
    let ChannelParty::Owned {
        lightning_wallet,
        onchain_wallet,
    } = party.party
    else {
        return Ok(());
    };
    if party.contribution_sats == 0 {
        return Ok(());
    }
    let stem = format!("channel:{}:side:{}", channel.channel_id, party.side.label());
    let contribution_msats = sats_to_msats(party.contribution_sats)?;
    postings.push(intent(
        format!("{stem}:funding:lightning"),
        crate::instruments::channel(lightning_wallet, channel.funding_outpoint),
        asset,
        EntrySide::Debit,
        contribution_msats,
        AccountRole::LightningAsset,
    )?);
    if !has_claims {
        postings.push(intent(
            format!("{stem}:funding:wallet"),
            clams_ledger::Instrument::wallet(onchain_wallet),
            asset,
            EntrySide::Credit,
            contribution_msats,
            AccountRole::WalletAsset,
        )?);
    }
    Ok(())
}
