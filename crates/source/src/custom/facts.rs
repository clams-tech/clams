#![doc = "Mapped CSV source facts, normalization evidence and review reasons."]
use crate::Timestamp;
use serde::{Deserialize, Serialize};
#[doc = r" Custom statement facts; callers retain original bytes separately."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomStatement {
    #[doc = "Zero-based layout selected by the CSV header."]
    pub layout_index: usize,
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
    #[doc = "Canonical field name selected by the event mapping."]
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
    #[doc = "Complete principal of one fee-free managed balance movement."]
    Movement,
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
    #[doc = "A named ignore rule matched."]
    Skipped,
    #[doc = "The other ledger entry with this source ID carries the assembled trade."]
    IncludedInTrade,
    #[doc = "A single signed fill leg awaiting the other side in this statement."]
    TradeLeg(super::paired::TradeLeg),
    #[doc = r" Supported source facts."]
    Supported(CustomEvent),
    #[doc = r" Malformed, ambiguous, or unsupported evidence retained for review."]
    Review(CustomReviewReason),
}

#[doc = r" Supported source-native events; no accounting classification is implied."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CustomEvent {
    #[doc = "Fiat balance movement or fee-free Bitcoin payout."]
    ManagedMovement(CustomMovement),
    #[doc = r" Gross managed BTC receipt."]
    ManagedDeposit(CustomTransfer),
    #[doc = r" Fee-exclusive managed BTC send."]
    ManagedWithdrawal(CustomTransfer),
    #[doc = r" Gross managed BTC/fiat trade."]
    ManagedTrade(CustomTrade),
}

#[doc = "Source facts for one balance movement and its optional fee."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomMovement {
    #[doc = "Normalized source timestamp."]
    pub timestamp: Timestamp,
    #[doc = "Source-reported kind of balance movement."]
    pub kind: CustomMovementKind,
    #[doc = "Exact moved principal in the source denomination."]
    pub amount: CustomMoney,
    #[doc = "Exact fee charged from the managed balance when the mapping declares one, including observed zero."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fee: Option<CustomMoney>,
}

#[doc = "Source-reported kind of standalone managed balance movement."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomMovementKind {
    #[doc = "A fiat deposit into the managed account."]
    Deposit,
    #[doc = "A fiat withdrawal from the managed account."]
    Withdrawal,
    #[doc = "An interest payment credited in Bitcoin."]
    InterestPayout,
    #[doc = "A mining reward credited in Bitcoin."]
    MiningPayout,
}

impl CustomMovementKind {
    #[doc = "Returns whether this movement reports Bitcoin principal."]
    #[must_use]
    pub const fn is_bitcoin(self) -> bool {
        matches!(self, Self::InterestPayout | Self::MiningPayout)
    }
}

#[doc = r" Exact managed BTC principal, complete explicit fee and optional Bitcoin transaction ID."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomTransfer {
    #[doc = r" Normalized source timestamp."]
    pub timestamp: Timestamp,
    #[doc = r" Gross for a deposit; fee-exclusive for a withdrawal, in millisatoshis."]
    pub principal_msat: u64,
    #[doc = r" Complete explicit fee in millisatoshis, including observed zero."]
    pub fee_msat: u64,
    #[doc = r" Canonical lowercase 64-hex Bitcoin transaction ID when declared and nonempty."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub txid: Option<String>,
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CustomMoney {
    #[doc = r" Bitcoin millisatoshis."]
    BtcMsat(u64),
    #[doc = r" US cents."]
    UsdCents(u64),
    #[doc = r" Minor units of the mapping's single declared quote currency."]
    QuoteMinor(u64),
    #[doc = r" Exact fixed-precision decimal amount in a named fiat or stablecoin quote currency."]
    Asset(CustomAssetAmount),
}

#[doc = r" Exact nonnegative amount in a named fiat or stablecoin quote asset."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomAssetAmount {
    #[doc = r" Canonical uppercase asset code declared by the mapping, such as `USD` or `DAI`."]
    pub code: String,
    #[doc = r" Exact fixed-scale decimal text formatted at `precision` decimal places."]
    pub amount: String,
    #[doc = r" Decimal precision matching the bound catalogue asset."]
    pub precision: u8,
}

impl CustomMoney {
    #[doc = "Returns whether this money amount is denominated in Bitcoin."]
    #[must_use]
    pub const fn is_bitcoin(&self) -> bool {
        matches!(self, Self::BtcMsat(_))
    }

    #[doc = "Returns whether this money amount is exact zero."]
    #[must_use]
    pub fn is_zero(&self) -> bool {
        match self {
            Self::BtcMsat(0) | Self::UsdCents(0) | Self::QuoteMinor(0) => true,
            Self::BtcMsat(_) | Self::UsdCents(_) | Self::QuoteMinor(_) => false,
            Self::Asset(value) => {
                !value.amount.is_empty()
                    && value
                        .amount
                        .bytes()
                        .all(|byte| byte == b'0' || byte == b'.')
            }
        }
    }

    #[doc = "Returns whether two money values represent the same asset."]
    #[must_use]
    pub fn same_asset(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::BtcMsat(_), Self::BtcMsat(_))
            | (Self::UsdCents(_), Self::UsdCents(_))
            | (Self::QuoteMinor(_), Self::QuoteMinor(_)) => true,
            (Self::Asset(left), Self::Asset(right)) => left.code == right.code,
            (Self::BtcMsat(_), Self::UsdCents(_) | Self::QuoteMinor(_) | Self::Asset(_))
            | (Self::UsdCents(_), Self::BtcMsat(_) | Self::QuoteMinor(_) | Self::Asset(_))
            | (Self::QuoteMinor(_), Self::BtcMsat(_) | Self::UsdCents(_) | Self::Asset(_))
            | (Self::Asset(_), Self::BtcMsat(_) | Self::UsdCents(_) | Self::QuoteMinor(_)) => false,
        }
    }
}

#[doc = r" Typed reason that one row cannot be supported."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CustomReviewReason {
    #[doc = "The file contains no complete, unambiguous debit and credit for the fill."]
    IncompleteTradePair,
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
    #[doc = r" A selected transaction ID was nonempty and not a valid 64-hex Bitcoin txid."]
    InvalidTxid,
    #[doc = r" First row for a duplicated canonical source identity."]
    DuplicateSourceId(String),
    #[doc = r" Later row for a duplicated canonical source identity."]
    DuplicateSourceOccurrence(String),
}
