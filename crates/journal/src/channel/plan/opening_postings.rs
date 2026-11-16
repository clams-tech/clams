#![doc = "Postings for channel opening pushes and open fees."]
use super::{
    AccountRole, AssetId, ChannelPlanError, ChannelPosting, ChannelTransaction, EntrySide,
    FeeSource, JournalPlan, LifecycleJournal, PushTreatment, ValidatedFundingChannel,
    canonical_pushes, fee_line_stem, intent, journal_value, plan, push_line_stem,
};
use crate::instruments::channel as channel_instrument;

pub(super) fn plan_pushes(
    transaction: &ChannelTransaction,
    channels: &[ValidatedFundingChannel<'_>],
    asset: AssetId,
    timestamp: clams_ledger::DateTime<clams_ledger::Utc>,
) -> Result<Vec<JournalPlan>, ChannelPlanError> {
    let mut plans = Vec::new();
    let mut channels: Vec<_> = channels.iter().collect();
    channels.sort_by(|left, right| left.0.channel_id.cmp(&right.0.channel_id));
    for (channel, parties) in channels {
        let mut postings = Vec::new();
        for push in canonical_pushes(&channel.pushes)? {
            let from = parties.get(push.from);
            let to = parties.get(push.to);
            let stem = push_line_stem(&channel.channel_id, push.from, push.to, push.treatment);
            let in_channel = |wallet| channel_instrument(wallet, channel.funding_outpoint);
            match (from.party.lightning_wallet(), to.party.lightning_wallet()) {
                (Some(from_wallet), Some(to_wallet)) => {
                    postings.push(intent(
                        format!("{stem}:from"),
                        in_channel(from_wallet),
                        asset,
                        EntrySide::Credit,
                        push.amount_msats,
                        AccountRole::LightningAsset,
                    )?);
                    postings.push(intent(
                        format!("{stem}:to"),
                        in_channel(to_wallet),
                        asset,
                        EntrySide::Debit,
                        push.amount_msats,
                        AccountRole::LightningAsset,
                    )?);
                }
                (Some(from_wallet), None) => {
                    postings.push(intent(
                        format!("{stem}:lightning"),
                        in_channel(from_wallet),
                        asset,
                        EntrySide::Credit,
                        push.amount_msats,
                        AccountRole::LightningAsset,
                    )?);
                    postings.push(intent(
                        format!("{stem}:external"),
                        in_channel(from_wallet),
                        asset,
                        EntrySide::Debit,
                        push.amount_msats,
                        outgoing_push_role(push.treatment),
                    )?);
                }
                (None, Some(to_wallet)) => {
                    postings.extend(received_push_postings(
                        &stem,
                        in_channel(to_wallet),
                        asset,
                        push.amount_msats,
                    )?);
                }
                (None, None) => {}
            }
        }
        if !postings.is_empty() {
            plans.push(plan(
                journal_value(
                    transaction,
                    LifecycleJournal::Push {
                        channel_id: &channel.channel_id,
                    },
                ),
                timestamp,
                crate::ChannelActivityKind::Push,
                postings,
            )?);
        }
    }
    Ok(plans)
}
pub(super) fn received_push_postings(
    stem: &str,
    instrument: clams_ledger::Instrument,
    asset: AssetId,
    amount_msats: u64,
) -> Result<[ChannelPosting; 2], ChannelPlanError> {
    Ok([
        intent(
            format!("{stem}:lightning"),
            instrument,
            asset,
            EntrySide::Debit,
            amount_msats,
            AccountRole::LightningAsset,
        )?,
        intent(
            format!("{stem}:external"),
            instrument,
            asset,
            EntrySide::Credit,
            amount_msats,
            AccountRole::ReceivedPush,
        )?,
    ])
}
pub(super) const fn outgoing_push_role(treatment: PushTreatment) -> AccountRole {
    match treatment {
        PushTreatment::Counterparty => AccountRole::Counterparty,
        PushTreatment::LiquidityFee => AccountRole::LiquidityFee,
    }
}
pub(super) fn add_open_fee_postings(
    transaction: &ChannelTransaction,
    asset: AssetId,
    postings: &mut Vec<ChannelPosting>,
) -> Result<(), ChannelPlanError> {
    for allocation in transaction.fee_allocations() {
        let FeeSource::Wallet(wallet) = allocation.source else {
            continue;
        };
        let stem = fee_line_stem(allocation);
        let amount_msats = allocation.amount_msats;
        let wallet = clams_ledger::Instrument::wallet(wallet);
        postings.push(intent(
            format!("{stem}:expense"),
            wallet,
            asset,
            EntrySide::Debit,
            amount_msats,
            AccountRole::Fee,
        )?);
        postings.push(intent(
            format!("{stem}:wallet"),
            wallet,
            asset,
            EntrySide::Credit,
            amount_msats,
            AccountRole::WalletAsset,
        )?);
    }
    Ok(())
}
