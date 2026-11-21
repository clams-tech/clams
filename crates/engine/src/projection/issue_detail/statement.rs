#![doc = "Readable statement review reasons from the source's typed composition result."]

use crate::river::RIVER_SOURCE;
use clams_core::{
    custom::CustomCompositionReview, phoenix::PhoenixCompositionReview,
    river::RiverCompositionReview,
};

#[doc = "Recognizes current source reason codes and preserves every other retained explanation as text."]
#[must_use]
pub fn statement_review_reason(source: Option<&str>, reason: &str) -> String {
    if source == Some(RIVER_SOURCE)
        && let Ok(code) = serde_json::from_str::<RiverCompositionReview>(reason)
    {
        return river(&code).to_owned();
    }
    if source == Some(crate::custom::CUSTOM_SOURCE)
        && let Ok(code) = serde_json::from_str::<CustomCompositionReview>(reason)
    {
        return custom(&code).to_owned();
    }
    if matches!(
        source,
        Some(crate::PHOENIX_PAYMENT_HISTORY_SOURCE | crate::PHOENIXD_PAYMENT_HISTORY_SOURCE)
    ) && let Ok(code) = serde_json::from_str::<PhoenixCompositionReview>(reason)
    {
        return phoenix(&code).to_owned();
    }
    reason.to_owned()
}

const fn river(reason: &RiverCompositionReview) -> &'static str {
    match reason {
        RiverCompositionReview::Source(_) => "River statement row is unsupported or malformed",
        RiverCompositionReview::MissingReference => "River statement row has no provider reference",
        RiverCompositionReview::InvalidReference => {
            "River statement row has an invalid provider reference"
        }
        RiverCompositionReview::ContradictoryAmounts => {
            "River principal and fees cannot be accounted for together"
        }
        RiverCompositionReview::AmbiguousReceiveFee => {
            "The River receipt does not establish who paid its fee"
        }
        RiverCompositionReview::InvalidTimestamp => {
            "River timestamp cannot be represented in the ledger"
        }
        RiverCompositionReview::InvalidTradeBinding => {
            "River trade requires a valid USD asset binding"
        }
    }
}

const fn custom(reason: &CustomCompositionReview) -> &'static str {
    match reason {
        CustomCompositionReview::Source(_) => "Custom statement row is malformed or ambiguous",
        CustomCompositionReview::InvalidSourceId => {
            "Custom statement row has an invalid source identity"
        }
        CustomCompositionReview::MissingUsdBinding => "Custom trade requires a USD asset binding",
        CustomCompositionReview::InvalidAssetBinding => {
            "Custom trade must use the configured BTC and quote assets"
        }
        CustomCompositionReview::ContradictoryAmounts => {
            "Custom statement amounts contradict the account movement"
        }
        CustomCompositionReview::DepositFee => {
            "The Custom deposit fee cannot be applied as a receipt charge"
        }
        CustomCompositionReview::InvalidTimestamp => {
            "Custom timestamp cannot be represented in the ledger"
        }
    }
}

const fn phoenix(reason: &PhoenixCompositionReview) -> &'static str {
    match reason {
        PhoenixCompositionReview::Source(_) => "Phoenix statement row is unsupported or malformed",
        PhoenixCompositionReview::InvalidSourceId => {
            "Phoenix statement row has an invalid source identity"
        }
        PhoenixCompositionReview::InvalidPaymentHash => {
            "Phoenix statement row has an invalid payment hash"
        }
        PhoenixCompositionReview::ContradictoryAmounts => {
            "Phoenix amount and routing fee contradict the payment direction"
        }
        PhoenixCompositionReview::InvalidTimestamp => {
            "Phoenix timestamp cannot be represented in the ledger"
        }
    }
}
