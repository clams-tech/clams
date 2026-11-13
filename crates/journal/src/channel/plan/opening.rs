#![doc = "Posting plans for channel funding."]
use super::{
    AssetId, ChannelPlanError, ChannelPlanOutcome, ChannelReviewReason, ChannelSkipReason,
    ChannelTransaction, FundingChannel, NodeWalletFundingTime,
};

mod funding;

#[doc = r" Plans a complete funding transaction, including single/dual-funded channels,"]
#[doc = r" multiple funding outputs, exact mining fees, and opening pushes."]
#[doc = r""]
#[doc = r" The returned vector contains one `channel.open` plan for all owned funding"]
#[doc = r" contributions and fees followed by one `channel.push` plan per channel with"]
#[doc = r" economically relevant pushes. All canonical push allocations for that channel"]
#[doc = r" share a source-stable journal identity, independent of their accounting"]
#[doc = r" treatment. Contributions are explicit facts; they are never inferred as"]
#[doc = r" owned inputs minus change."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`ChannelPlanError`] if exact arithmetic, fact validation, or"]
#[doc = r" deterministic identifier construction fails."]
pub fn plan_channel_funding(
    transaction: &ChannelTransaction,
    channels: &[FundingChannel],
    asset: AssetId,
) -> Result<ChannelPlanOutcome, ChannelPlanError> {
    plan_funding(transaction, channels, asset, None)
}

#[doc = r" Plans a funding transaction using a separately typed node-reported"]
#[doc = r" transaction timestamp."]
#[doc = r""]
#[doc = r" The transaction facts must not contain a generic active-chain confirmation."]
#[doc = r" The supplied source must be one of the transaction observation sources."]
#[doc = r" This path shares all funding, ownership, conservation, and fee checks with"]
#[doc = r" [`plan_channel_funding`]; only the timestamp authority differs."]
#[doc = r""]
#[doc = r" The caller must separately establish and retain the node's positive"]
#[doc = r" confirmation count, block height, and block hash. This planner does not"]
#[doc = r" establish active-chain inclusion or finality from those node assertions."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`ChannelPlanError`] for exact arithmetic, fact validation, or"]
#[doc = r" deterministic identifier construction failures."]
pub fn plan_node_wallet_channel_funding(
    transaction: &ChannelTransaction,
    channels: &[FundingChannel],
    asset: AssetId,
    node_time: NodeWalletFundingTime,
) -> Result<ChannelPlanOutcome, ChannelPlanError> {
    if transaction.transaction().confirmation().is_some() {
        return Ok(ChannelPlanOutcome::NeedsReview(
            ChannelReviewReason::NodeWalletConflictsWithChainConfirmation,
        ));
    }
    if !transaction
        .transaction()
        .sources()
        .contains(&node_time.source_connection())
    {
        return Ok(ChannelPlanOutcome::NeedsReview(
            ChannelReviewReason::NodeWalletSourceMismatch {
                source: node_time.source_connection(),
            },
        ));
    }
    plan_funding(
        transaction,
        channels,
        asset,
        Some(node_time.transaction_timestamp()),
    )
}

fn plan_funding(
    transaction: &ChannelTransaction,
    channels: &[FundingChannel],
    asset: AssetId,
    node_timestamp: Option<clams_ledger::DateTime<clams_ledger::Utc>>,
) -> Result<ChannelPlanOutcome, ChannelPlanError> {
    if channels.is_empty() {
        return Ok(ChannelPlanOutcome::Skipped(ChannelSkipReason::NoChannels));
    }
    match funding::prepare(transaction, channels, node_timestamp)? {
        funding::Preparation::Review(review) => Ok(ChannelPlanOutcome::NeedsReview(review)),
        funding::Preparation::Ready(preparation) => {
            funding::compose(transaction, &preparation, asset)
        }
    }
}
