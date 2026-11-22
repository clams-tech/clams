#![doc = "River statement, row and limit types."]
use crate::Cause;
use crate::Timestamp;
use crate::csv_mapping::CsvMappingDecodeError;
use serde::{Deserialize, Serialize};

#[doc = r" Caller-selected bounds; exceeding any bound rejects the entire file."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RiverLimits {
    #[doc = r" Maximum original file bytes."]
    pub max_bytes: usize,
    #[doc = r" Maximum decoded bytes in one field."]
    pub max_field_bytes: usize,
    #[doc = r" Maximum columns, including unknown extensions."]
    pub max_columns: usize,
}

#[doc = r" Statement facts. Retain original bytes separately for replay."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RiverStatement {
    #[doc = "Zero-based layout selected by the CSV header."]
    pub layout_index: usize,
    #[doc = r" Original file length."]
    pub byte_length: u64,
    #[doc = r" Every data record in source order, including review records."]
    pub rows: Vec<RiverRow>,
}

#[doc = r" One source record. Reference codes are scoped by the caller's River account."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RiverRow {
    #[doc = r" Original record location and content hash."]
    pub provenance: RiverRowProvenance,
    #[doc = r" Provider reference, retained even when the record cannot be interpreted."]
    pub reference_code: Option<String>,
    #[doc = r" Supported facts or explicit review."]
    pub outcome: RiverRowOutcome,
}

#[doc = r" Original byte provenance, distinct from provider transaction identity."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RiverRowProvenance {
    #[doc = r" One-based data record index (header excluded)."]
    pub row_number: u64,
    #[doc = r" Inclusive original byte offset."]
    pub byte_start: u64,
    #[doc = r" Exclusive original byte offset, including record terminator if present."]
    pub byte_end: u64,
}

#[doc = r" A source interpretation, never an accounting classification."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RiverRowOutcome {
    #[doc = r" Supported BTC movement evidence."]
    Supported(RiverTransfer),
    #[doc = r" Supported BTC/USD exchange evidence."]
    Trade(RiverTrade),
    #[doc = r" A cash movement or balance adjustment of one currency."]
    Movement(RiverMovement),
    #[doc = r" A move between River sub-accounts; it books nothing and raises no issue."]
    InternalTransfer,
    #[doc = r" Unusable or unsupported evidence retained for review."]
    Review(RiverReviewReason),
}

#[doc = r" A River BTC movement; principal and fee are deliberately separate."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RiverTransfer {
    #[doc = r" Source date, normalized to UTC."]
    pub timestamp: Timestamp,
    #[doc = r" Native account direction."]
    pub direction: RiverDirection,
    #[doc = r" Positive principal excluding fees, in exact millisatoshis."]
    pub amount_msat: u64,
    #[doc = r" BTC fee in millisatoshis; an empty fee column is zero."]
    pub fee_msat: u64,
    #[doc = r" Uninterpreted source method, not proof of a Bitcoin protocol."]
    pub method: Option<String>,
    #[doc = r" Uninterpreted destination, not ownership evidence."]
    pub destination: Option<String>,
    #[doc = r" Uninterpreted transaction identifier, not settlement evidence."]
    pub transaction_id: Option<String>,
}

#[doc = r" A single-currency cash movement or adjustment; principal only."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RiverMovement {
    #[doc = r" Source date, normalized to UTC."]
    pub timestamp: Timestamp,
    #[doc = r" What happened to the managed balance."]
    pub kind: RiverMovementKind,
    #[doc = r" Positive principal in the row's own currency."]
    pub amount: RiverMoney,
    #[doc = r" Uninterpreted provider method."]
    pub method: Option<String>,
    #[doc = r" Uninterpreted provider transaction identifier."]
    pub transaction_id: Option<String>,
}

#[doc = r" The native transaction type of a [`RiverMovement`]."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RiverMovementKind {
    #[doc = r" Cash Deposit, or Miscellaneous with only a Received amount: principal enters the account."]
    Deposit,
    #[doc = r" Cash Withdrawal, or Miscellaneous with only a Sent amount: principal leaves the account."]
    Withdrawal,
    #[doc = r" Mining Payout: bitcoin mined for the account enters it."]
    MiningPayout,
    #[doc = r" Interest Payout: bitcoin interest enters the account."]
    InterestPayout,
}

#[doc = r" Native direction in the managed River account."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RiverDirection {
    #[doc = r" Principal enters the account."]
    Receive,
    #[doc = r" Principal leaves the account."]
    Send,
}

#[doc = r" Typed row-level review without substituting missing evidence."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RiverReviewReason {
    #[doc = r" Native transaction type is outside the supported movement and trade contract."]
    UnsupportedType(String),
    #[doc = r" An undocumented status column requires explicit interpretation."]
    UnsupportedStatus,
    #[doc = r" Required provider reference is absent."]
    MissingReference,
    #[doc = r" Source date is malformed or outside the timestamp contract."]
    InvalidTimestamp,
    #[doc = r" Missing or malformed exact unsigned quantity."]
    InvalidAmount(String),
    #[doc = r" Amount and currency are not a complete supported currency pair."]
    UnsupportedCurrency(String),
    #[doc = r" Contradictory principal or opposite-direction amount."]
    ContradictoryAmounts,
    #[doc = r" Record has a different field count from the header."]
    FieldCount,
}

#[doc = r" Whole-file failures: no partial statement is returned."]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RiverDecodeError {
    #[doc = "A source cell could not be transformed to its canonical value."]
    #[error(transparent)]
    Transform(CsvMappingDecodeError),
    #[doc = "The selected CSV mapping could not be compiled."]
    #[error(transparent)]
    Mapping(crate::custom::CustomMappingError),
    #[doc = r" A caller-selected bound was exceeded."]
    #[error("River CSV exceeds {0} limit: {1}")]
    Limit(&'static str, Cause),
    #[doc = r" Neither Account Activity nor realized-sales headers."]
    #[error("River CSV has invalid headers; export River Account Activity as CSV")]
    Headers,
    #[doc = r" The compact Bitcoin Activity export, which omits references and transaction types."]
    #[error(
        "River Bitcoin Activity CSV is not supported; export River Account Activity as CSV instead"
    )]
    BitcoinActivity,
    #[doc = r" Invalid UTF-8 or malformed CSV syntax."]
    #[error("River CSV syntax is invalid: {0}")]
    Syntax(Cause),
}

#[doc = r" Exact source-native money; no conversion rate is inferred."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RiverMoney {
    #[doc = r" Bitcoin in millisatoshis."]
    BtcMsat(u64),
    #[doc = r" United States dollars in cents."]
    UsdCents(u64),
}

#[doc = r" Native exchange direction."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RiverTradeSide {
    #[doc = r" USD principal exchanged for BTC principal."]
    Buy,
    #[doc = r" BTC principal exchanged for USD principal."]
    Sell,
}

#[doc = r" A trade observation with gross principal separated from fees."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RiverTrade {
    #[doc = r" Source date normalized to UTC."]
    pub timestamp: Timestamp,
    #[doc = r" Native buy or sell direction."]
    pub side: RiverTradeSide,
    #[doc = r" Positive outgoing principal excluding fees."]
    pub sent: RiverMoney,
    #[doc = r" Positive incoming principal excluding fees."]
    pub received: RiverMoney,
    #[doc = r" Explicit fee; an empty fee column is zero and leaves this absent."]
    pub fee: Option<RiverMoney>,
    #[doc = r" Uninterpreted source label; caller supplies account binding."]
    pub source: Option<String>,
    #[doc = r" Uninterpreted destination label; caller supplies account binding."]
    pub destination: Option<String>,
    #[doc = r" Uninterpreted provider method."]
    pub method: Option<String>,
    #[doc = r" Uninterpreted provider transaction identifier."]
    pub transaction_id: Option<String>,
}

impl From<CsvMappingDecodeError> for RiverDecodeError {
    fn from(fault: CsvMappingDecodeError) -> Self {
        match fault {
            CsvMappingDecodeError::Syntax(cause) => Self::Syntax(cause),
            CsvMappingDecodeError::Limit(name, cause) => Self::Limit(name, cause),
            CsvMappingDecodeError::Headers | CsvMappingDecodeError::AmbiguousHeaders => {
                Self::Headers
            }
            CsvMappingDecodeError::Mapping(error) => Self::Mapping(error),
            transform @ (CsvMappingDecodeError::Transform { .. }
            | CsvMappingDecodeError::Json(..)) => Self::Transform(transform),
        }
    }
}

impl From<chrono::ParseError> for RiverReviewReason {
    fn from(_: chrono::ParseError) -> Self {
        Self::InvalidTimestamp
    }
}

impl From<crate::TimestampError> for RiverReviewReason {
    fn from(_: crate::TimestampError) -> Self {
        Self::InvalidTimestamp
    }
}
