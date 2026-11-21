#![doc = "Custom statement types and their bounds."]
use crate::Timestamp;
use serde::{Deserialize, Serialize};

#[doc = r" Maximum raw mapping JSON bytes."]
pub const MAX_CUSTOM_MAPPING_BYTES: usize = 8 * 1024;
#[doc = r" Maximum immutable source-stream namespace bytes."]
pub const MAX_CUSTOM_STREAM_ID_BYTES: usize = 64;
#[doc = r" Maximum selected provider source identity bytes."]
pub const MAX_CUSTOM_SOURCE_ID_BYTES: usize = 384;
#[doc = r" Maximum decoded bytes in one CSV field."]
pub const MAX_CUSTOM_FIELD_BYTES: usize = 512;
#[doc = r" Maximum columns, including uninterpreted columns."]
pub const MAX_CUSTOM_COLUMNS: usize = 64;
#[doc = r" Maximum event patterns in one mapping."]
pub const MAX_CUSTOM_PATTERNS: usize = 16;
#[doc = r" Maximum exact predicates in one pattern."]
pub const MAX_CUSTOM_PREDICATES_PER_PATTERN: usize = 4;

#[doc = r" Caller-selected statement bounds, capped by the Custom decoder contract."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomLimits {
    #[doc = r" Maximum original file bytes."]
    pub max_bytes: usize,
    #[doc = r" Maximum decoded bytes in one field."]
    pub max_field_bytes: usize,
    #[doc = r" Maximum columns, including uninterpreted columns."]
    pub max_columns: usize,
}

impl CustomLimits {
    #[doc = r" Standard bounds compatible with durable statement storage."]
    pub const STANDARD: Self = Self {
        max_bytes: 64 * 1024 * 1024,
        max_field_bytes: MAX_CUSTOM_FIELD_BYTES,
        max_columns: MAX_CUSTOM_COLUMNS,
    };
}

#[doc = r" Complete immutable interpretation mapping for one logical CSV stream."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomCsvMapping {
    #[doc = r" Stable policy-level namespace, independent of pattern names and event kinds."]
    pub stream_id: String,
    #[doc = r" Common provider event identity selector."]
    pub source_id: CustomColumnSelector,
    #[doc = r" Common source settlement-time mapping."]
    pub timestamp: CustomTimestampMapping,
    #[doc = r" Currency and accounting precision for `quote` and `quote_minor` amounts."]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote_asset: Option<CustomQuoteAsset>,
    #[doc = r" Bounded event mappings tested in source order."]
    pub patterns: Vec<CustomPattern>,
}

#[doc = r" One explicitly named fiat quote currency for a Custom CSV mapping."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomQuoteAsset {
    #[doc = r" Three-letter uppercase currency code matching the book's catalogue."]
    pub code: String,
    #[doc = r" Decimal places in the book's accounting unit for that currency."]
    pub precision: u8,
}

#[doc = r" One named column and its explicit whitespace policy."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomColumnSelector {
    #[doc = r" Exact case-sensitive header name."]
    pub column: String,
    #[doc = r" Explicit handling before parsing the selected value."]
    pub handling: CustomTextHandling,
}

#[doc = r" Selected text handling; no other normalization occurs."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomTextHandling {
    #[doc = r" Use the decoded field unchanged."]
    Exact,
    #[doc = r" Remove Unicode leading and trailing whitespace explicitly."]
    Trim,
}

#[doc = r" One common timestamp selector and exact encoding."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomTimestampMapping {
    #[doc = r" Timestamp column selector."]
    pub selector: CustomColumnSelector,
    #[doc = r" Exact accepted timestamp representation."]
    pub encoding: CustomTimestampEncoding,
}

#[doc = r" Supported timestamp encodings."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomTimestampEncoding {
    #[doc = r" RFC3339 with an explicit offset and at most nanosecond precision."]
    Rfc3339,
    #[doc = r" Exact signed Unix seconds."]
    UnixSeconds,
    #[doc = r" Exact signed Unix milliseconds."]
    UnixMilliseconds,
}

#[doc = r" One named all-of pattern and its source-fact interpretation."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomPattern {
    #[doc = r" Diagnostic name, excluded from economic identity."]
    pub name: String,
    #[doc = r" Exact case-sensitive predicates, all of which must match."]
    pub all_of: Vec<CustomExactPredicate>,
    #[doc = r" Facts selected when this is the sole matching pattern."]
    pub event: CustomEventMapping,
}

#[doc = r" One exact case-sensitive column predicate."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomExactPredicate {
    #[doc = r" Exact header name."]
    pub column: String,
    #[doc = r" Exact decoded value, including whitespace."]
    pub equals: String,
}

#[doc = r" Supported one-row event mappings."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CustomEventMapping {
    #[doc = r" Managed BTC receipt whose mapped principal is gross before fees."]
    ManagedDeposit {
        #[doc = r" Positive gross receipt."]
        gross_principal: CustomAmountMapping,
        #[doc = r" Complete explicit BTC fee."]
        fee: CustomAmountMapping,
    },
    #[doc = r" Managed BTC send whose mapped principal excludes fees."]
    ManagedWithdrawal {
        #[doc = r" Positive fee-exclusive principal."]
        principal_excluding_fee: CustomAmountMapping,
        #[doc = r" Complete explicit BTC fee."]
        fee: CustomAmountMapping,
    },
    #[doc = r" One completed managed BTC/fiat statement transaction."]
    ManagedTrade {
        #[doc = r" Positive gross sold leg."]
        gross_sold: CustomAmountMapping,
        #[doc = r" Positive gross bought leg."]
        gross_bought: CustomAmountMapping,
        #[doc = r" Complete explicit fee in one traded asset."]
        fee: CustomAmountMapping,
    },
}

#[doc = r" Exact source selector, sign, and unit for one monetary value."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomAmountMapping {
    #[doc = r" Selected column or explicit zero-fee assertion."]
    pub selector: CustomAmountSelector,
    #[doc = r" Required source sign representation."]
    pub sign: CustomAmountSign,
    #[doc = r" Exact source denomination."]
    pub unit: CustomAmountUnit,
}

#[doc = r" Closed source of one mapped amount."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomAmountSelector {
    #[doc = r" Select a column with explicit text handling."]
    Column(CustomColumnSelector),
    #[doc = r" Assert that the complete fee is exactly zero."]
    LiteralZero,
}

#[doc = r" Required source sign representation."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomAmountSign {
    #[doc = r" No sign prefix is accepted."]
    Unsigned,
    #[doc = r" Exactly one leading minus is required; negative zero is rejected."]
    Negative,
}

#[doc = r" Supported source denominations."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomAmountUnit {
    #[doc = r" Bitcoin decimal text, normalized to millisatoshis at precision 11."]
    Btc,
    #[doc = r" Satoshi decimal text, normalized to millisatoshis at precision 3."]
    Sat,
    #[doc = r" Integer millisatoshis."]
    Msat,
    #[doc = r" US dollar decimal text, normalized to cents at precision 2."]
    Usd,
    #[doc = r" Integer US cents."]
    UsdCent,
    #[doc = r" Decimal text in the mapping's declared fiat quote currency."]
    Quote,
    #[doc = r" Integer minor units in the mapping's declared fiat quote currency."]
    QuoteMinor,
}

#[doc = r" Custom statement facts; callers retain original bytes separately."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomStatement {
    #[doc = r" Original byte length."]
    pub byte_length: u64,
    #[doc = r" Every data row in source order, including review rows."]
    pub rows: Vec<CustomRow>,
}

#[doc = r" One source row with exact selected evidence and an interpretation."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomRow {
    #[doc = r" Original row location."]
    pub provenance: CustomRowProvenance,
    #[doc = r" `custom:{stream_id}:{selected_id}` when source selection is valid."]
    pub source_id: Option<String>,
    #[doc = r" Exact selected source text and matched patterns."]
    pub evidence: CustomRowEvidence,
    #[doc = r" Supported source facts or a typed review."]
    pub outcome: CustomRowOutcome,
}

#[doc = r" Exact original row provenance, separate from economic identity."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomRowProvenance {
    #[doc = r" One-based data row index, excluding the header."]
    pub row_number: u64,
    #[doc = r" Inclusive original byte offset."]
    pub byte_start: u64,
    #[doc = r" Exclusive original byte offset, including its terminator when present."]
    pub byte_end: u64,
}

#[doc = r" Exact selected values; unknown columns remain in retained original bytes."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomRowEvidence {
    #[doc = r" Exact decoded source identity before explicit handling."]
    pub raw_source_id: Option<String>,
    #[doc = r" Exact decoded timestamp before explicit handling."]
    pub raw_timestamp: Option<String>,
    #[doc = r" Every mapping-referenced column, sorted by exact header name."]
    pub referenced_columns: Vec<CustomReferencedColumn>,
    #[doc = r" Selected monetary values for the sole matching pattern."]
    pub amounts: Vec<CustomSelectedAmount>,
    #[doc = r" Every matching pattern name in mapping order."]
    pub matched_patterns: Vec<String>,
}

#[doc = r" Exact decoded value of one mapping-referenced column."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomReferencedColumn {
    #[doc = r" Exact case-sensitive header selected by the mapping."]
    pub column: String,
    #[doc = r" Exact decoded cell; absent when a short row omits the field."]
    pub raw_value: Option<String>,
}

#[doc = r" Exact selected evidence for one monetary role."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomSelectedAmount {
    #[doc = r" Meaning assigned by the mapping."]
    pub role: CustomAmountRole,
    #[doc = r" Exact column text or explicit literal zero."]
    pub value: CustomSelectedValue,
}

#[doc = r" Closed selected-value representation."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomSelectedValue {
    #[doc = r" Exact decoded selected cell; absent when a short row omits it."]
    Column(Option<String>),
    #[doc = r" Explicit complete zero-fee assertion."]
    LiteralZero,
}

#[doc = r" Monetary role selected from a row."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomAmountRole {
    #[doc = r" Gross deposit principal."]
    GrossDepositPrincipal,
    #[doc = r" Withdrawal principal excluding fee."]
    WithdrawalPrincipalExcludingFee,
    #[doc = r" Gross sold trade leg."]
    GrossSold,
    #[doc = r" Gross bought trade leg."]
    GrossBought,
    #[doc = r" Complete explicit fee."]
    Fee,
}

#[doc = r" One row's source interpretation."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CustomRowOutcome {
    #[doc = r" Supported source facts."]
    Supported(CustomEvent),
    #[doc = r" Malformed, ambiguous, or unsupported evidence retained for review."]
    Review(CustomReviewReason),
}

#[doc = r" Supported source-native events; no accounting classification is implied."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CustomEvent {
    #[doc = r" Gross managed BTC receipt."]
    ManagedDeposit(CustomTransfer),
    #[doc = r" Fee-exclusive managed BTC send."]
    ManagedWithdrawal(CustomTransfer),
    #[doc = r" Gross managed BTC/fiat trade."]
    ManagedTrade(CustomTrade),
}

#[doc = r" Exact managed BTC principal and complete explicit fee."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomTransfer {
    #[doc = r" Normalized source timestamp."]
    pub timestamp: Timestamp,
    #[doc = r" Gross for a deposit; fee-exclusive for a withdrawal, in millisatoshis."]
    pub principal_msat: u64,
    #[doc = r" Complete explicit fee in millisatoshis, including observed zero."]
    pub fee_msat: u64,
}

#[doc = r" Exact completed BTC/fiat exchange facts."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomTrade {
    #[doc = r" Normalized source timestamp."]
    pub timestamp: Timestamp,
    #[doc = r" Positive gross sold leg."]
    pub gross_sold: CustomMoney,
    #[doc = r" Positive gross bought leg."]
    pub gross_bought: CustomMoney,
    #[doc = r" Complete explicit fee in one traded asset, including observed zero."]
    pub fee: CustomMoney,
}

#[doc = r" Exact normalized source-native money without rate conversion."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CustomMoney {
    #[doc = r" Bitcoin millisatoshis."]
    BtcMsat(u64),
    #[doc = r" US cents."]
    UsdCents(u64),
    #[doc = r" Minor units of the mapping's declared fiat quote currency."]
    QuoteMinor(u64),
}

#[doc = r" Typed reason that one row cannot be supported."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CustomReviewReason {
    #[doc = r" The row has a different field count from the header."]
    FieldCount,
    #[doc = r" No nonempty source identity was selected."]
    MissingSourceId,
    #[doc = r" The selected source identity violates the stable identity contract."]
    InvalidSourceId,
    #[doc = r" No nonempty timestamp was selected."]
    MissingTimestamp,
    #[doc = r" The selected timestamp does not match its exact encoding."]
    InvalidTimestamp,
    #[doc = r" No pattern matched exactly."]
    UnmatchedPattern,
    #[doc = r" More than one pattern matched; their diagnostic names are retained."]
    AmbiguousPatterns(Vec<String>),
    #[doc = r" A selected amount column was absent or empty."]
    MissingAmount(CustomAmountRole),
    #[doc = r" A selected amount violated its sign, unit, precision, or range."]
    InvalidAmount(CustomAmountRole),
    #[doc = r" A principal or trade leg was exactly zero."]
    ZeroPrincipal(CustomAmountRole),
    #[doc = r" First row for a duplicated canonical source identity."]
    DuplicateSourceId(String),
    #[doc = r" Later row for a duplicated canonical source identity."]
    DuplicateSourceOccurrence(String),
}
