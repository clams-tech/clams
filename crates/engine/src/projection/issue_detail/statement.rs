#![doc = "Readable statement review reasons from the source's typed composition result."]

use crate::river::RIVER_SOURCE;
use clams_core::{
    custom::CustomCompositionReview, phoenix::PhoenixCompositionReview,
    river::RiverCompositionReview,
};
use clams_source::{
    custom::{CustomAmountRole, CustomReviewReason},
    phoenix::PhoenixReviewReason,
    river::RiverReviewReason,
};

#[doc = "Recognizes current source reason codes and preserves every other retained explanation as text."]
#[must_use]
pub fn statement_review_reason(source: Option<&str>, reason: &str) -> String {
    if source == Some(RIVER_SOURCE)
        && let Ok(code) = serde_json::from_str::<RiverCompositionReview>(reason)
    {
        return river(&code);
    }
    if source == Some(crate::custom::CUSTOM_SOURCE)
        && let Ok(code) = serde_json::from_str::<CustomCompositionReview>(reason)
    {
        return custom(&code);
    }
    if matches!(
        source,
        Some(crate::PHOENIX_PAYMENT_HISTORY_SOURCE | crate::PHOENIXD_PAYMENT_HISTORY_SOURCE)
    ) && let Ok(code) = serde_json::from_str::<PhoenixCompositionReview>(reason)
    {
        return phoenix(&code);
    }
    reason.to_owned()
}

fn river(reason: &RiverCompositionReview) -> String {
    match reason {
        RiverCompositionReview::Source(source) => river_source(source),
        RiverCompositionReview::MissingReference => {
            "River statement row has no provider reference".to_owned()
        }
        RiverCompositionReview::InvalidReference => {
            "River statement row has an invalid provider reference".to_owned()
        }
        RiverCompositionReview::ContradictoryAmounts => {
            "River principal and fees cannot be accounted for together".to_owned()
        }
        RiverCompositionReview::AmbiguousReceiveFee => {
            "The River receipt does not establish who paid its fee".to_owned()
        }
        RiverCompositionReview::InvalidTimestamp => {
            "River timestamp cannot be represented in the ledger".to_owned()
        }
        RiverCompositionReview::InvalidTradeBinding => {
            "River trade requires a valid USD asset binding".to_owned()
        }
    }
}

fn river_source(reason: &RiverReviewReason) -> String {
    match reason {
        RiverReviewReason::UnsupportedType(kind) => {
            format!("River statement row has unsupported transaction type `{kind}`")
        }
        RiverReviewReason::UnsupportedStatus => {
            "River statement row has an unsupported status column value".to_owned()
        }
        RiverReviewReason::MissingReference => {
            "River statement row is missing its provider reference column".to_owned()
        }
        RiverReviewReason::InvalidTimestamp => {
            "River statement row has an invalid timestamp in the date column".to_owned()
        }
        RiverReviewReason::InvalidAmount(col) => {
            format!("River statement row has an invalid amount in column `{col}`")
        }
        RiverReviewReason::UnsupportedCurrency(cur) => {
            format!("River statement row has an unsupported currency `{cur}`")
        }
        RiverReviewReason::ContradictoryAmounts => {
            "River statement row has contradictory sent/received amounts".to_owned()
        }
        RiverReviewReason::FieldCount => {
            "River statement row has a different column count from the CSV header".to_owned()
        }
    }
}

fn custom(reason: &CustomCompositionReview) -> String {
    match reason {
        CustomCompositionReview::Source(source) => custom_source(source),
        CustomCompositionReview::InvalidSourceId => {
            "Custom statement row has an invalid source identity".to_owned()
        }
        CustomCompositionReview::MissingUsdBinding => {
            "Custom trade requires a USD asset binding".to_owned()
        }
        CustomCompositionReview::InvalidAssetBinding => {
            "Custom trade must use the configured BTC and quote assets".to_owned()
        }
        CustomCompositionReview::ContradictoryAmounts => {
            "Custom statement amounts contradict the account movement".to_owned()
        }
        CustomCompositionReview::InvalidTimestamp => {
            "Custom timestamp cannot be represented in the ledger".to_owned()
        }
    }
}

fn custom_source(reason: &CustomReviewReason) -> String {
    match reason {
        CustomReviewReason::IncompleteTradePair => {
            "Custom CSV trade row is missing a complete debit/credit pair".to_owned()
        }
        CustomReviewReason::FieldCount => {
            "Custom CSV row has a different column count from the header".to_owned()
        }
        CustomReviewReason::MissingSourceId => {
            "Custom CSV row is missing its mapped source_id column value".to_owned()
        }
        CustomReviewReason::InvalidSourceId => {
            "Custom CSV row has an invalid mapped source_id value".to_owned()
        }
        CustomReviewReason::MissingTimestamp => {
            "Custom CSV row is missing its mapped timestamp column value".to_owned()
        }
        CustomReviewReason::InvalidTimestamp => {
            "Custom CSV row has an invalid timestamp in its mapped date/time column".to_owned()
        }
        CustomReviewReason::UnmatchedPattern => {
            "Custom CSV row did not match any configured mapping pattern".to_owned()
        }
        CustomReviewReason::AmbiguousPatterns(names) => {
            format!(
                "Custom CSV row matched multiple mapping patterns: {}",
                names.join(", ")
            )
        }
        CustomReviewReason::MissingAmount(role) => {
            format!(
                "Custom CSV row is missing a value in the {} amount column",
                amount_role(*role)
            )
        }
        CustomReviewReason::InvalidAmount(role) => {
            format!(
                "Custom CSV row has an invalid numeric value in the {} amount column",
                amount_role(*role)
            )
        }
        CustomReviewReason::ZeroPrincipal(role) => {
            format!(
                "Custom CSV row has a zero {} principal amount",
                amount_role(*role)
            )
        }
        CustomReviewReason::InvalidTxid => {
            "Custom CSV row has a malformed 64-hex txid column value".to_owned()
        }
        CustomReviewReason::DuplicateSourceId(id)
        | CustomReviewReason::DuplicateSourceOccurrence(id) => {
            format!("Custom CSV row duplicates source_id `{id}`")
        }
    }
}

const fn amount_role(role: CustomAmountRole) -> &'static str {
    match role {
        CustomAmountRole::Movement => "movement",
        CustomAmountRole::GrossDepositPrincipal => "deposit principal",
        CustomAmountRole::WithdrawalPrincipalExcludingFee => "withdrawal principal",
        CustomAmountRole::GrossSold => "sold leg",
        CustomAmountRole::GrossBought => "bought leg",
        CustomAmountRole::Fee => "fee",
    }
}

fn phoenix(reason: &PhoenixCompositionReview) -> String {
    match reason {
        PhoenixCompositionReview::Source(source) => phoenix_source(source),
        PhoenixCompositionReview::InvalidSourceId => {
            "Phoenix statement row has an invalid source identity".to_owned()
        }
        PhoenixCompositionReview::InvalidPaymentHash => {
            "Phoenix statement row has an invalid payment hash".to_owned()
        }
        PhoenixCompositionReview::ContradictoryAmounts => {
            "Phoenix amount and routing fee contradict the payment direction".to_owned()
        }
        PhoenixCompositionReview::InvalidTimestamp => {
            "Phoenix timestamp cannot be represented in the ledger".to_owned()
        }
    }
}

fn phoenix_source(reason: &PhoenixReviewReason) -> String {
    match reason {
        PhoenixReviewReason::UnsupportedType(kind) => {
            format!("Phoenix statement row has unsupported type `{kind}`")
        }
        PhoenixReviewReason::MissingField(col) => {
            format!("Phoenix statement row is missing required column `{col}`")
        }
        PhoenixReviewReason::InvalidTimestamp => {
            "Phoenix statement row has an invalid RFC 3339 timestamp".to_owned()
        }
        PhoenixReviewReason::InvalidId => {
            "Phoenix statement row has an invalid payment UUID".to_owned()
        }
        PhoenixReviewReason::InvalidAmount => {
            "Phoenix statement row has an invalid amount value".to_owned()
        }
        PhoenixReviewReason::InvalidFeeCredit => {
            "Phoenix statement row has an invalid fee_credit value".to_owned()
        }
        PhoenixReviewReason::InvalidMiningFee => {
            "Phoenix statement row has an invalid mining_fee value".to_owned()
        }
        PhoenixReviewReason::InvalidServiceFee => {
            "Phoenix statement row has an invalid service_fee value".to_owned()
        }
        PhoenixReviewReason::InvalidPaymentHash => {
            "Phoenix statement row has an invalid payment_hash value".to_owned()
        }
        PhoenixReviewReason::FieldCount => {
            "Phoenix statement row has a different column count from the header".to_owned()
        }
    }
}
