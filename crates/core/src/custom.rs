#![doc = r" Pure Custom CSV statement composition. One immutable `stream_id` binds a source-ID selector, a timestamp selector and exact predicate patterns; each row must match exactly one pattern and the mapping never infers missing semantics."]

mod movement;
mod serde_text;
mod trade;
mod transfer;

use bitcoin::Network;
use clams_journal::{
    trade::{ManagedTrade, ManagedTradeError},
    transfer::{
        MAX_TRANSFER_ID_BYTES, ManagedMovement, ManagedTransferEndpoint, ManagedTransferError,
        TransferDirection,
    },
};
use clams_ledger::{AssetId, ConnectionId, JournalId, MAX_PRECISION, Timestamp};
use clams_source::custom::{
    CustomEvent, CustomReviewReason, CustomRow, CustomRowOutcome, MAX_CUSTOM_SOURCE_ID_BYTES,
    MAX_CUSTOM_STREAM_ID_BYTES,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[doc = r" Caller-established ownership, assets and activity network."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomStatementContext {
    #[doc = r" Explicitly owned managed connection."]
    #[serde(with = "serde_text")]
    pub owned_connection: ConnectionId,
    #[doc = r" Caller-established BTC asset identity using satoshi units and msat precision."]
    #[serde(with = "serde_text")]
    pub bitcoin_asset: AssetId,
    #[doc = r" Explicit Bitcoin network accepted by the managed endpoint."]
    #[serde(with = "serde_text")]
    pub network: Network,
    #[doc = "Optional single fiat or stablecoin asset binding used by mapped trades and balance movements."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trade: Option<CustomTradeContext>,
    #[doc = "Optional named fiat and stablecoin asset bindings keyed by canonical asset code."]
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub quote_assets: BTreeMap<String, CustomTradeContext>,
}

#[doc = r" Explicit quote asset binding for managed BTC/fiat trades."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomTradeContext {
    #[doc = r" Caller-established fiat asset identity."]
    #[serde(with = "serde_text")]
    pub quote_asset: AssetId,
    #[doc = r" Accounting precision of the quote asset in the book."]
    pub quote_precision: u8,
}

#[doc = r" One row's accounting eligibility."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CustomRowComposition {
    #[doc = "The source rule excludes this row or another row carries the completed fill."]
    Skipped,
    #[doc = r" Validated managed transfer endpoint."]
    Endpoint(ManagedTransferEndpoint),
    #[doc = r" Validated completed managed trade."]
    Trade(ManagedTrade),
    #[doc = "Validated standalone movement of managed fiat or Bitcoin."]
    Movement(ManagedMovement),
    #[doc = r" Retained row cannot safely become accounting activity."]
    Review(CustomCompositionReview),
}

#[doc = r" Evidence gap or contradiction preventing composition."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CustomCompositionReview {
    #[doc = r" Source decoder's malformed or ambiguous classification."]
    Source(CustomReviewReason),
    #[doc = r" Directly constructed facts do not carry a valid canonical Custom identity."]
    InvalidSourceId,
    #[doc = "A trade or fiat movement lacks an explicit quote asset binding."]
    MissingUsdBinding,
    #[doc = r" Directly constructed trade legs do not represent the bound asset pair."]
    InvalidAssetBinding,
    #[doc = r" Principal, fee, or checked account movement is contradictory."]
    ContradictoryAmounts,
    #[doc = r" Source time cannot be represented by the ledger."]
    InvalidTimestamp,
}

#[doc = r" Invalid application binding or planner construction."]
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CustomCompositionError {
    #[doc = r" An invalid quote precision or a shared identity for BTC and quote roles."]
    #[error("Custom statement context is invalid")]
    InvalidContext,
    #[doc = r" Persistence must supply a positive retained source revision."]
    #[error("Custom source revision must be positive")]
    InvalidRevision,
    #[doc = "The managed endpoint or standalone movement rejected supplied facts."]
    #[error(transparent)]
    Endpoint(#[from] ManagedTransferError),
    #[doc = r" The managed trade rejected supplied facts."]
    #[error(transparent)]
    Trade(#[from] ManagedTradeError),
}

impl CustomStatementContext {
    #[doc = r" Validates policy-level asset bindings independently of source rows."]
    #[doc = r""]
    #[doc = r" Every rust-bitcoin network is supported. Missing trade context is valid"]
    #[doc = r" for transfer-only files and becomes a row review only when a trade occurs."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`CustomCompositionError::InvalidContext`] for an out-of-range quote precision"]
    #[doc = r" or when the BTC and quote roles share one asset identity."]
    pub fn validate(&self) -> Result<(), CustomCompositionError> {
        let invalid = |binding: &CustomTradeContext| {
            binding.quote_asset == self.bitcoin_asset || binding.quote_precision > MAX_PRECISION
        };
        if self.trade.as_ref().is_some_and(invalid)
            || self.quote_assets.values().any(invalid)
            || self.quote_assets.keys().any(String::is_empty)
        {
            return Err(CustomCompositionError::InvalidContext);
        }
        Ok(())
    }
}

#[doc = r" Composes one retained Custom row using explicit caller policy."]
#[doc = r""]
#[doc = r" Context validation occurs before row classification, including when every"]
#[doc = r" row is already a review. Source identity is independent of pattern and kind;"]
#[doc = r" provenance and file hashes never replace it."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects invalid context, zero revision, or facts rejected by an owned planner."]
pub fn compose_custom_row(
    row: &CustomRow,
    context: &CustomStatementContext,
    revision: u64,
) -> Result<CustomRowComposition, CustomCompositionError> {
    context.validate()?;
    if revision == 0 {
        return Err(CustomCompositionError::InvalidRevision);
    }
    let event = match &row.outcome {
        CustomRowOutcome::Skipped | CustomRowOutcome::IncludedInTrade => {
            return Ok(CustomRowComposition::Skipped);
        }
        CustomRowOutcome::TradeLeg(_) => {
            return Ok(review(CustomCompositionReview::Source(
                clams_source::custom::CustomReviewReason::IncompleteTradePair,
            )));
        }
        CustomRowOutcome::Review(reason) => {
            return Ok(review(CustomCompositionReview::Source(reason.clone())));
        }
        CustomRowOutcome::Supported(event) => event,
    };
    let Some(source_id) = row
        .source_id
        .as_deref()
        .filter(|value| valid_source_id(value))
    else {
        return Ok(review(CustomCompositionReview::InvalidSourceId));
    };
    match event {
        CustomEvent::ManagedMovement(value) => {
            movement::compose(value, source_id, context, revision)
        }
        CustomEvent::ManagedDeposit(value) => transfer::compose(
            value,
            TransferDirection::Deposit,
            source_id,
            context,
            revision,
        ),
        CustomEvent::ManagedWithdrawal(value) => transfer::compose(
            value,
            TransferDirection::Withdrawal,
            source_id,
            context,
            revision,
        ),
        CustomEvent::ManagedTrade(value) => trade::compose(value, source_id, context, revision),
    }
}

pub(super) const fn timestamp(value: clams_source::Timestamp) -> Option<Timestamp> {
    Timestamp::from_timestamp(value.seconds(), value.nanoseconds())
}

pub(super) const fn review(reason: CustomCompositionReview) -> CustomRowComposition {
    CustomRowComposition::Review(reason)
}

fn valid_source_id(value: &str) -> bool {
    if value.len() > MAX_TRANSFER_ID_BYTES || JournalId::new(value).is_err() {
        return false;
    }
    let Some((stream, native)) = value
        .strip_prefix("custom:")
        .and_then(|rest| rest.split_once(':'))
    else {
        return false;
    };
    !stream.is_empty()
        && stream.len() <= MAX_CUSTOM_STREAM_ID_BYTES
        && stream
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        && !native.is_empty()
        && native.len() <= MAX_CUSTOM_SOURCE_ID_BYTES
        && native.trim() == native
        && !native.chars().any(char::is_control)
}
