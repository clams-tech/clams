#![doc = "Phoenix statement, row and limit types."]
use crate::Cause;
use crate::Timestamp;
use crate::csv_mapping::{CsvLimits, CsvMappingDecodeError};
use crate::rfc3339::TimestampTextError;
use serde::{Deserialize, Serialize};

#[doc = r" Caller-selected limits; exceeding one rejects the complete CSV."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhoenixLimits {
    #[doc = r" Maximum original file bytes."]
    pub max_bytes: usize,
    #[doc = r" Maximum decoded bytes in one field."]
    pub max_field_bytes: usize,
    #[doc = r" Maximum columns, including unknown extensions."]
    pub max_columns: usize,
}

#[doc = r" Phoenix history facts. The caller retains the original bytes."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhoenixStatement {
    #[doc = "Zero-based layout selected by the CSV header."]
    pub layout_index: usize,
    #[doc = r" Original file length."]
    pub byte_length: u64,
    #[doc = r" Every data record in source order, including review records."]
    pub rows: Vec<PhoenixRow>,
}

#[doc = r" One Phoenix record with raw decoded fields and an interpretation."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhoenixRow {
    #[doc = "Mapped UUID text when it differs from the original decoded cell."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mapped_id: Option<String>,
    #[doc = r" Original record location and content hash."]
    pub provenance: PhoenixRowProvenance,
    #[doc = r" Exact decoded values for known columns, including malformed values."]
    pub evidence: PhoenixRowEvidence,
    #[doc = r" Supported ordinary payment facts or explicit review."]
    pub outcome: PhoenixRowOutcome,
}

#[doc = r" Original byte provenance, distinct from Phoenix payment identity."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhoenixRowProvenance {
    #[doc = r" One-based data record index, with the header excluded."]
    pub row_number: u64,
    #[doc = r" Inclusive byte offset in the original file."]
    pub byte_start: u64,
    #[doc = r" Exclusive byte offset, including the record terminator when present."]
    pub byte_end: u64,
}

#[doc = r" Raw decoded values for every documented Phoenix CSV column."]
#[doc = r""]
#[doc = r" Unknown columns remain available through the retained original row bytes."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhoenixRowEvidence {
    #[doc = r" Source date text."]
    pub date: Option<String>,
    #[doc = r" Source payment UUID text."]
    pub id: Option<String>,
    #[doc = r" Source row-type text."]
    pub payment_type: Option<String>,
    #[doc = r" Signed wallet movement in millisatoshis."]
    pub amount_msat: Option<String>,
    #[doc = r" Presentation-only fiat amount text; it is not a rate observation."]
    pub amount_fiat: Option<String>,
    #[doc = r" Signed fee-credit delta in millisatoshis."]
    pub fee_credit_msat: Option<String>,
    #[doc = r" Mining fee in satoshis."]
    pub mining_fee_sat: Option<String>,
    #[doc = r" Presentation-only mining-fee fiat text."]
    pub mining_fee_fiat: Option<String>,
    #[doc = r" Service or routing fee in millisatoshis."]
    pub service_fee_msat: Option<String>,
    #[doc = r" Presentation-only service-fee fiat text."]
    pub service_fee_fiat: Option<String>,
    #[doc = r" BOLT payment hash text."]
    pub payment_hash: Option<String>,
    #[doc = r" On-chain transaction identifier text."]
    pub tx_id: Option<String>,
    #[doc = r" Uninterpreted Phoenix destination text."]
    pub destination: Option<String>,
    #[doc = r" Uninterpreted Phoenix description text."]
    pub description: Option<String>,
}

#[doc = r" A source interpretation, independent of accounting classification."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PhoenixRowOutcome {
    #[doc = r" Typed Phoenix payment facts."]
    Supported(PhoenixPayment),
    #[doc = r" Malformed or unsupported evidence retained for review."]
    Review(PhoenixReviewReason),
}

#[doc = r" Supported source-native payment direction."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PhoenixDirection {
    #[doc = r" Complete wallet debit, including fees."]
    Sent,
    #[doc = r" Net wallet receipt; fees withheld from the gross are in addition."]
    Received,
}

#[doc = r" Phoenix's own row type, which fixes the direction and whether the row is a Lightning payment."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PhoenixKind {
    #[doc = r" `lightning_sent`: an outgoing Lightning payment."]
    LightningSent,
    #[doc = r" `lightning_received`: an incoming Lightning payment."]
    LightningReceived,
    #[doc = r" `swap_in`: on-chain funds spliced into the Lightning balance."]
    SwapIn,
    #[doc = r" `legacy_swap_in`: on-chain funds swapped in by a legacy Phoenix version."]
    LegacySwapIn,
    #[doc = r" `legacy_pay_to_open`: a legacy incoming payment that opened a channel."]
    LegacyPayToOpen,
    #[doc = r" `swap_out`: Lightning funds spliced out to an on-chain address."]
    SwapOut,
    #[doc = r" `legacy_swap_out`: Lightning funds swapped out by a legacy Phoenix version."]
    LegacySwapOut,
    #[doc = r" `fee_bumping`: a splice that only bumps the feerate of an earlier transaction."]
    FeeBumping,
    #[doc = r" `liquidity_purchase`: inbound liquidity bought from the LSP."]
    LiquidityPurchase,
    #[doc = r" `channel_close`: the channel balance paid out on-chain."]
    ChannelClose,
}

impl PhoenixKind {
    #[doc = r" Parses a Phoenix row type, or returns `None` for a type outside this list."]
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "lightning_sent" => Self::LightningSent,
            "lightning_received" => Self::LightningReceived,
            "swap_in" => Self::SwapIn,
            "legacy_swap_in" => Self::LegacySwapIn,
            "legacy_pay_to_open" => Self::LegacyPayToOpen,
            "swap_out" => Self::SwapOut,
            "legacy_swap_out" => Self::LegacySwapOut,
            "fee_bumping" => Self::FeeBumping,
            "liquidity_purchase" => Self::LiquidityPurchase,
            "channel_close" => Self::ChannelClose,
            _ => return None,
        })
    }

    #[doc = r" Whether the wallet is debited or credited by this row type."]
    #[must_use]
    pub const fn direction(self) -> PhoenixDirection {
        match self {
            Self::LightningReceived | Self::SwapIn | Self::LegacySwapIn | Self::LegacyPayToOpen => {
                PhoenixDirection::Received
            }
            Self::LightningSent
            | Self::SwapOut
            | Self::LegacySwapOut
            | Self::FeeBumping
            | Self::LiquidityPurchase
            | Self::ChannelClose => PhoenixDirection::Sent,
        }
    }

    #[doc = r" Whether the row is a Lightning payment that carries a payment hash."]
    #[must_use]
    pub const fn is_lightning(self) -> bool {
        matches!(self, Self::LightningSent | Self::LightningReceived)
    }
}

#[doc = r" Exact ordinary Lightning facts exposed by Phoenix."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhoenixPayment {
    #[doc = r" Settlement time normalized to UTC."]
    pub timestamp: Timestamp,
    #[doc = r" Canonical source payment UUID."]
    pub id: String,
    #[doc = r" Source row type."]
    pub kind: PhoenixKind,
    #[doc = r" Source-native direction, fixed by the row type."]
    pub direction: PhoenixDirection,
    #[doc = r" Signed complete wallet movement in millisatoshis."]
    pub signed_amount_msat: i64,
    #[doc = r" Signed fee-credit delta: the part of the amount that settled against the fee credit."]
    pub fee_credit_msat: i64,
    #[doc = r" On-chain mining fee linked to this payment."]
    pub mining_fee_sat: u64,
    #[doc = r" Service fee: included in a send's debit, withheld from a receipt."]
    pub service_fee_msat: u64,
    #[doc = r" Lowercase 32-byte BOLT payment hash in hexadecimal; present on Lightning rows only."]
    pub payment_hash: Option<String>,
    #[doc = r" Source transaction ID when Phoenix links on-chain liquidity activity."]
    pub tx_id: Option<String>,
}

#[doc = r" Typed reason a row cannot enter ordinary Lightning composition."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PhoenixReviewReason {
    #[doc = r" Native row type is not one Phoenix exports."]
    UnsupportedType(String),
    #[doc = r" A required field is absent."]
    MissingField(String),
    #[doc = r" Source date is not strict RFC3339 or exceeds timestamp precision."]
    InvalidTimestamp,
    #[doc = r" Source payment identity is not a canonical UUID."]
    InvalidId,
    #[doc = r" Signed wallet amount is malformed or contradicts the row direction."]
    InvalidAmount,
    #[doc = r" Fee-credit text is malformed."]
    InvalidFeeCredit,
    #[doc = r" Mining-fee text is malformed."]
    InvalidMiningFee,
    #[doc = r" Service-fee text is malformed."]
    InvalidServiceFee,
    #[doc = r" Payment hash is absent, malformed, or noncanonical."]
    InvalidPaymentHash,
    #[doc = r" Record has a different field count from the header."]
    FieldCount,
}

#[doc = r" Whole-file failures; no partial statement is returned."]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PhoenixDecodeError {
    #[doc = r" A caller-selected bound was exceeded."]
    #[error("Phoenix CSV exceeds {0} limit: {1}")]
    Limit(&'static str, Cause),
    #[doc = r" Required headers are missing, duplicated, empty, or case-mismatched."]
    #[error(
        "Phoenix wallet-payment CSV has invalid headers; export the payments CSV from Phoenix or phoenixd without editing its header row. Nothing was imported"
    )]
    Headers,
    #[doc = "Local mapping rules are invalid or select more than one matching layout."]
    #[error(transparent)]
    Mapping(CsvMappingDecodeError),
    #[doc = r" Input is invalid UTF-8 or malformed CSV."]
    #[error(
        "Phoenix CSV syntax is invalid: {0}; re-export the file as UTF-8 CSV. Nothing was imported"
    )]
    Syntax(Cause),
}

impl From<uuid::Error> for PhoenixReviewReason {
    fn from(_: uuid::Error) -> Self {
        Self::InvalidId
    }
}

impl From<CsvMappingDecodeError> for PhoenixDecodeError {
    fn from(error: CsvMappingDecodeError) -> Self {
        match error {
            CsvMappingDecodeError::Headers => Self::Headers,
            CsvMappingDecodeError::Syntax(cause) => Self::Syntax(cause),
            CsvMappingDecodeError::Limit(name, cause) => Self::Limit(name, cause),
            CsvMappingDecodeError::Mapping(_)
            | CsvMappingDecodeError::AmbiguousHeaders
            | CsvMappingDecodeError::Json(..)
            | CsvMappingDecodeError::Transform { .. } => Self::Mapping(error),
        }
    }
}

impl From<PhoenixLimits> for CsvLimits {
    fn from(limits: PhoenixLimits) -> Self {
        Self {
            max_bytes: limits.max_bytes,
            max_columns: limits.max_columns,
            max_field_bytes: limits.max_field_bytes,
        }
    }
}

impl From<TimestampTextError> for PhoenixReviewReason {
    fn from(_: TimestampTextError) -> Self {
        Self::InvalidTimestamp
    }
}
