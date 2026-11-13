#![doc = r" Pure Phoenix and Phoenixd payment-history composition. Row presence, payment hashes and descriptions do not establish ownership, counterparty identity or complete wallet history."]

mod serde_text;
mod source;

use bitcoin::Network;
use clams_journal::transfer::{
    LightningTransferEndpoint, LightningTransferEndpointInput, ManagedTransferError,
};
use clams_ledger::{AssetId, ConnectionId, DateTime, Utc};
use clams_source::phoenix::{PhoenixReviewReason, PhoenixRow, PhoenixRowOutcome};
use serde::{Deserialize, Serialize};

#[doc = r" Caller-established wallet ownership, BTC binding and activity network."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhoenixStatementContext {
    #[doc = r" Logical Phoenix or Phoenixd connection explicitly asserted to be owned."]
    #[serde(with = "serde_text")]
    pub owned_connection: ConnectionId,
    #[doc = r" Caller-established BTC asset identity."]
    #[serde(with = "serde_text")]
    pub bitcoin_asset: AssetId,
    #[doc = r" Bitcoin network of the selected wallet activity."]
    #[serde(with = "serde_text")]
    pub network: Network,
}

#[doc = r" One row's ordinary Lightning accounting eligibility."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhoenixRowComposition {
    #[doc = r" Validated external Lightning endpoint."]
    Supported(Box<LightningTransferEndpoint>),
    #[doc = r" Retained row cannot safely become an endpoint."]
    Review(PhoenixCompositionReview),
}

#[doc = r" Evidence gap or contradiction that prevents ordinary composition."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PhoenixCompositionReview {
    #[doc = r" Source decoder's malformed or unsupported classification."]
    Source(PhoenixReviewReason),
    #[doc = r" Directly constructed source facts have an invalid UUID."]
    InvalidSourceId,
    #[doc = r" Directly constructed source facts have an invalid payment hash."]
    InvalidPaymentHash,
    #[doc = r" Signed amount or included routing fee contradicts the direction."]
    ContradictoryAmounts,
    #[doc = r" Source time cannot be represented by the ledger."]
    InvalidTimestamp,
}

#[doc = r" Invalid application binding or endpoint construction."]
#[derive(Debug, thiserror::Error)]
pub enum PhoenixCompositionError {
    #[doc = r" Persistence must supply a positive retained source revision."]
    #[error("Phoenix source revision must be positive")]
    InvalidRevision,
    #[doc = r" The Lightning endpoint rejected source facts or application binding."]
    #[error(transparent)]
    Endpoint(#[from] ManagedTransferError),
}

#[doc = r" Composes one retained Phoenix or Phoenixd row as a Lightning transfer endpoint."]
#[doc = r""]
#[doc = r" The row UUID is source identity; its payment hash never replaces it."]
#[doc = r" The fee is `service_fee_msat` plus `mining_fee_sat`. The LSP fee credit is held"]
#[doc = r" inside the wallet balance. A non-negative `fee_credit_msat` only adds to that credit"]
#[doc = r" and changes no posting. A negative one is credit spent on the fee: a received"]
#[doc = r" `amount_msat` is net of the fee paid from the channel, so the wallet gains"]
#[doc = r" `amount_msat + fee_credit_msat` and the counterparty gross is that plus the fee."]
#[doc = r" Sent amounts are complete wallet debits that include the fee; received amounts"]
#[doc = r" are net of the fee, which is added back to obtain the gross. Rows without a"]
#[doc = r" Lightning payment hash settle on-chain or against the LSP, and their"]
#[doc = r" counterparty is unknown."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a zero source revision or invalid validated endpoint."]
pub fn compose_phoenix_row(
    row: &PhoenixRow,
    context: &PhoenixStatementContext,
    revision: u64,
) -> Result<PhoenixRowComposition, PhoenixCompositionError> {
    if revision == 0 {
        return Err(PhoenixCompositionError::InvalidRevision);
    }
    let payment = match &row.outcome {
        PhoenixRowOutcome::Review(reason) => {
            return Ok(review(PhoenixCompositionReview::Source(reason.clone())));
        }
        PhoenixRowOutcome::Supported(payment) => payment,
    };
    if !source::valid_uuid(&payment.id) {
        return Ok(review(PhoenixCompositionReview::InvalidSourceId));
    }
    let hash_valid = payment
        .payment_hash
        .as_deref()
        .map_or(!payment.kind.is_lightning(), source::valid_hash);
    if !hash_valid {
        return Ok(review(PhoenixCompositionReview::InvalidPaymentHash));
    }
    let Some(settled_at) = DateTime::<Utc>::from_timestamp(
        payment.timestamp.seconds(),
        payment.timestamp.nanoseconds(),
    ) else {
        return Ok(review(PhoenixCompositionReview::InvalidTimestamp));
    };
    let Some(source) = source::endpoint_source(payment, context, settled_at) else {
        return Ok(review(PhoenixCompositionReview::ContradictoryAmounts));
    };
    let endpoint = LightningTransferEndpoint::try_from(LightningTransferEndpointInput {
        asset_id: context.bitcoin_asset.to_string(),
        revision,
        source,
    })?;
    Ok(PhoenixRowComposition::Supported(Box::new(endpoint)))
}

const fn review(reason: PhoenixCompositionReview) -> PhoenixRowComposition {
    PhoenixRowComposition::Review(reason)
}
