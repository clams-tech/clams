#![doc = "Public types, bounds and errors for pure transfer pairing suggestions."]

use std::fmt;

use clams_ledger::{Amount, AssetId, ConnectionId, Timestamp};
use thiserror::Error;

use super::super::{JournalLine, TransferEndpointFacts, TransferTerms};

#[doc = "Default forward pairing window in seconds (24 hours)."]
pub const DEFAULT_SUGGEST_WINDOW_SECONDS: i64 = 86_400;

#[doc = "Minimum allowed forward pairing window in seconds."]
pub const MIN_SUGGEST_WINDOW_SECONDS: i64 = 1;

#[doc = "Maximum allowed forward pairing window in seconds (7 days)."]
pub const MAX_SUGGEST_WINDOW_SECONDS: i64 = 604_800;

#[doc = "Default maximum tolerated in-transit fee in basis points (1%)."]
pub const DEFAULT_SUGGEST_MAX_FEE_BPS: u32 = 100;

#[doc = "Maximum allowed tolerated in-transit fee in basis points (50%)."]
pub const MAX_SUGGEST_FEE_BPS: u32 = 5_000;

#[doc = "Default maximum number of ranked suggestions returned."]
pub const DEFAULT_SUGGEST_LIMIT: usize = 50;

#[doc = "Minimum allowed number of ranked suggestions returned."]
pub const MIN_SUGGEST_LIMIT: usize = 1;

#[doc = "Maximum allowed number of ranked suggestions returned."]
pub const MAX_SUGGEST_LIMIT: usize = 1_000;

#[doc = "One unmatched posting line and its current source facts considered for transfer pairing."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransferSuggestionCandidate {
    #[doc = "Published journal and posting line identity."]
    pub line: JournalLine,
    #[doc = "Current source and user-decision facts for this counterleg."]
    pub facts: TransferEndpointFacts,
    #[doc = "Optional shared settlement identity such as a link key or payment hash."]
    pub settlement_key: Option<Vec<u8>>,
}

#[doc = "Caller-selected bounds and filters for read-only transfer pairing suggestions."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransferSuggestPolicy {
    #[doc = "Maximum forward time difference from departure to arrival in seconds (1..=604800)."]
    pub max_window_seconds: i64,
    #[doc = "Maximum tolerated in-transit fee in basis points (0..=5000)."]
    pub max_fee_bps: u32,
    #[doc = "Maximum number of ranked suggestions returned (1..=1000)."]
    pub limit: usize,
    #[doc = "Optional connection filter keeping pairs where either endpoint belongs to this connection."]
    pub connection_filter: Option<ConnectionId>,
    #[doc = "Optional asset filter keeping pairs where either endpoint carries this asset."]
    pub asset_filter: Option<AssetId>,
    #[doc = "Optional inclusive lower bound on departure accounting timestamp."]
    pub from: Option<Timestamp>,
    #[doc = "Optional exclusive upper bound on departure accounting timestamp."]
    pub to: Option<Timestamp>,
}

impl Default for TransferSuggestPolicy {
    fn default() -> Self {
        Self {
            max_window_seconds: DEFAULT_SUGGEST_WINDOW_SECONDS,
            max_fee_bps: DEFAULT_SUGGEST_MAX_FEE_BPS,
            limit: DEFAULT_SUGGEST_LIMIT,
            connection_filter: None,
            asset_filter: None,
            from: None,
            to: None,
        }
    }
}

impl TransferSuggestPolicy {
    #[doc = "Constructs the default suggestion policy (24h window, 100 bps max fee, limit 50)."]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[doc = "Validates all policy bounds."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns [`TransferSuggestError`] when any bound lies outside its supported range."]
    pub fn validate(&self) -> Result<(), TransferSuggestError> {
        if !(MIN_SUGGEST_WINDOW_SECONDS..=MAX_SUGGEST_WINDOW_SECONDS)
            .contains(&self.max_window_seconds)
        {
            return Err(TransferSuggestError::InvalidWindowSeconds(
                self.max_window_seconds,
            ));
        }
        if self.max_fee_bps > MAX_SUGGEST_FEE_BPS {
            return Err(TransferSuggestError::InvalidMaxFeeBps(self.max_fee_bps));
        }
        if !(MIN_SUGGEST_LIMIT..=MAX_SUGGEST_LIMIT).contains(&self.limit) {
            return Err(TransferSuggestError::InvalidLimit(self.limit));
        }
        if let (Some(from), Some(to)) = (self.from, self.to)
            && from >= to
        {
            return Err(TransferSuggestError::InvalidTimeRange);
        }
        Ok(())
    }
}

#[doc = "Errors raised while validating or evaluating transfer pairing suggestions."]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Error)]
pub enum TransferSuggestError {
    #[doc = "The configured window falls outside `1..=604800` seconds."]
    #[error("max_window_seconds {0} must be between 1 and 604800")]
    InvalidWindowSeconds(i64),
    #[doc = "The configured fee threshold exceeds `5000` basis points."]
    #[error("max_fee_bps {0} must be between 0 and 5000")]
    InvalidMaxFeeBps(u32),
    #[doc = "The configured suggestion limit falls outside `1..=1000`."]
    #[error("limit {0} must be between 1 and 1000")]
    InvalidLimit(usize),
    #[doc = "The configured start timestamp does not precede the end timestamp."]
    #[error("transfer suggestion start timestamp must precede end timestamp")]
    InvalidTimeRange,
    #[doc = "Exact integer arithmetic overflowed while evaluating a fee or timestamp bound."]
    #[error("transfer suggestion calculation overflowed exact integer arithmetic")]
    ArithmeticOverflow,
}

#[doc = "Deterministic confidence tier for a suggested transfer pair, ordered `High < Medium < Low`."]
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SuggestionTier {
    #[doc = "Shared settlement key, or unique zero-fee match within one hour."]
    High,
    #[doc = "Zero-fee match outside one hour or with alternatives, or unique fee-deducted match."]
    Medium,
    #[doc = "Fee-deducted match with one or more competing valid alternatives."]
    Low,
}

impl SuggestionTier {
    #[doc = "Stable lowercase identifier for this confidence tier."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }
}

impl fmt::Display for SuggestionTier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[doc = "Observable matching signal contributing to a suggested transfer pair."]
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SuggestionSignal {
    #[doc = "Departure and arrival amounts match exactly with zero in-transit fee."]
    ExactAmount,
    #[doc = "Arrival amount is smaller than departure within the configured fee threshold."]
    FeeDeducted,
    #[doc = "Both endpoints carry the same non-empty settlement key."]
    SharedSettlementId,
    #[doc = "Endpoints bridge Bitcoin and Liquid BTC across distinct assets."]
    CrossAssetPeg,
    #[doc = "Arrival precedes departure within the allowed cross-source timestamp skew."]
    CrossSourceSkew,
}

impl SuggestionSignal {
    #[doc = "Stable lowercase identifier for this matching signal."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ExactAmount => "exact_amount",
            Self::FeeDeducted => "fee_deducted",
            Self::SharedSettlementId => "shared_settlement_id",
            Self::CrossAssetPeg => "cross_asset_peg",
            Self::CrossSourceSkew => "cross_source_skew",
        }
    }
}

impl fmt::Display for SuggestionSignal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[doc = "One validated, ranked candidate pair for a manual transfer link."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransferSuggestion {
    #[doc = "Departure journal and posting line."]
    pub from: JournalLine,
    #[doc = "Arrival journal and posting line."]
    pub to: JournalLine,
    #[doc = "Departure accounting timestamp."]
    pub from_at: Timestamp,
    #[doc = "Arrival accounting timestamp."]
    pub to_at: Timestamp,
    #[doc = "Departure principal posting amount."]
    pub from_amount: Amount,
    #[doc = "Arrival principal posting amount."]
    pub to_amount: Amount,
    #[doc = "Resolved transfer terms guaranteeing eligibility for `resolve_transfer_link`."]
    pub terms: TransferTerms,
    #[doc = "Signed seconds from departure to arrival (`to_at - from_at`)."]
    pub time_delta_seconds: i64,
    #[doc = "Deterministic confidence tier."]
    pub tier: SuggestionTier,
    #[doc = "Observable matching signals for this pair."]
    pub signals: Vec<SuggestionSignal>,
    #[doc = "Count of other valid pairs sharing either `from` or `to`."]
    pub ambiguous_alternatives: usize,
}

#[doc = "Ranked transfer pairing suggestions produced from eligible unmatched endpoints."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransferSuggestionReport {
    #[doc = "Top ranked suggestions up to the requested policy limit."]
    pub suggestions: Vec<TransferSuggestion>,
    #[doc = "Whether additional valid suggestions were truncated by the policy limit."]
    pub truncated: bool,
    #[doc = "Total number of candidate endpoints scanned."]
    pub candidates_scanned: usize,
}
