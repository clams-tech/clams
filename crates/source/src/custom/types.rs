#![doc = "Custom statement types and their bounds."]
use super::CustomMovementKind;
use crate::csv_mapping::{CsvLayout, MappingVersion};
use serde::{Deserialize, Serialize};

#[doc = r" Maximum raw mapping JSON bytes."]
pub const MAX_CUSTOM_MAPPING_BYTES: usize = 32 * 1024;
#[doc = r" Maximum immutable source-stream namespace bytes."]
pub const MAX_CUSTOM_STREAM_ID_BYTES: usize = 64;
#[doc = r" Maximum selected provider source identity bytes."]
pub const MAX_CUSTOM_SOURCE_ID_BYTES: usize = 384;
#[doc = r" Maximum decoded bytes in one CSV field."]
pub const MAX_CUSTOM_FIELD_BYTES: usize = 512;
#[doc = r" Maximum columns, including uninterpreted columns."]
pub const MAX_CUSTOM_COLUMNS: usize = 64;
#[doc = r" Maximum event patterns in one mapping."]
pub const MAX_CUSTOM_PATTERNS: usize = 64;
#[doc = r" Maximum predicates in one pattern."]
pub const MAX_CUSTOM_PREDICATES_PER_PATTERN: usize = 8;
#[doc = r" Maximum declared quote assets in one mapping."]
pub const MAX_CUSTOM_QUOTE_ASSETS: usize = 16;
#[doc = r" Maximum exact values listed in one `one_of` or `not_one_of` predicate."]
pub const MAX_CUSTOM_PREDICATE_VALUES: usize = 64;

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
    #[doc = "Schema version declared by this mapping document, defaulting to `1.0`."]
    #[serde(default, skip_serializing_if = "MappingVersion::is_default")]
    pub version: MappingVersion,
    #[doc = r" Stable policy-level namespace, independent of pattern names and event kinds."]
    pub stream_id: String,
    #[doc = r" Common provider event identity selector."]
    pub source_id: CustomColumnSelector,
    #[doc = r" Common source settlement-time mapping."]
    pub timestamp: CustomTimestampMapping,
    #[doc = r" Single fiat or stablecoin quote currency for `quote` and `quote_minor` amounts."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote_asset: Option<CustomQuoteAsset>,
    #[doc = r" Multiple fiat or stablecoin quote currencies referenced by code on `quote` and `quote_minor` amounts."]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quote_assets: Vec<CustomQuoteAsset>,
    #[doc = r" Bounded event mappings tested in source order."]
    pub patterns: Vec<CustomPattern>,
    #[doc = "Optional source header alternatives feeding the canonical event selectors."]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layouts: Vec<CsvLayout>,
}

#[doc = r" One explicitly named fiat or stablecoin quote currency for a Custom CSV mapping."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomQuoteAsset {
    #[doc = r" Canonical uppercase asset code matching the book's catalogue, such as `USD` or `DAI`."]
    pub code: String,
    #[doc = r" Decimal places in the export's quote unit. A declared `quote_minor` uses this exact catalogue scale."]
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomTextHandling {
    #[doc = r" Use the decoded field unchanged."]
    #[default]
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
    #[doc = "UTC date and time in YYYY-MM-DD HH:MM:SS with optional nanoseconds."]
    UtcDateTime,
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

#[doc = r" One column predicate with exactly one explicit match condition."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomExactPredicate {
    #[doc = r" Exact header name."]
    pub column: String,
    #[doc = r" Exact decoded value that must match, including whitespace."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equals: Option<String>,
    #[doc = r" Exact decoded value that must not match."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_equals: Option<String>,
    #[doc = r" Exact decoded values, any of which satisfies the predicate."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub one_of: Option<Vec<String>>,
    #[doc = r" Exact decoded values, none of which may match."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_one_of: Option<Vec<String>>,
    #[doc = r" Require the decoded cell to be nonempty (`true`) or empty (`false`)."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub non_empty: Option<bool>,
}

impl CustomExactPredicate {
    #[doc = "Builds a predicate requiring an exact cell value."]
    #[must_use]
    pub fn equals(column: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            column: column.into(),
            equals: Some(value.into()),
            not_equals: None,
            one_of: None,
            not_one_of: None,
            non_empty: None,
        }
    }

    #[doc = "Evaluates this validated predicate against one decoded CSV cell."]
    #[must_use]
    pub fn matches(&self, cell: Option<&str>) -> bool {
        if let Some(expected) = &self.equals {
            return cell == Some(expected.as_str());
        }
        if let Some(excluded) = &self.not_equals {
            return cell.is_some_and(|value| value != excluded.as_str());
        }
        if let Some(allowed) = &self.one_of {
            return cell.is_some_and(|value| allowed.iter().any(|item| item == value));
        }
        if let Some(excluded) = &self.not_one_of {
            return cell.is_some_and(|value| excluded.iter().all(|item| item != value));
        }
        if let Some(required) = self.non_empty {
            return cell.is_some_and(|value| value.is_empty() != required);
        }
        false
    }
}

#[doc = r" Supported one-row event mappings."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CustomEventMapping {
    #[doc = "A non-economic row deliberately excluded by this rule."]
    Ignore,
    #[doc = "Standalone fiat or stablecoin deposit or withdrawal, or a fee-free Bitcoin payout."]
    ManagedMovement {
        #[doc = "What this source row says happened to the managed balance."]
        movement: CustomMovementKind,
        #[doc = "Positive principal magnitude with explicit source sign and denomination: gross for a deposit, fee-exclusive for a withdrawal."]
        amount: CustomAmountMapping,
        #[doc = "Fiat fee charged from the managed balance in the amount's asset. Omit when the source takes no fee from the balance."]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fee: Option<CustomAmountMapping>,
    },
    #[doc = "One signed side of a fill keyed by the common source ID. A debit is sold and a credit is bought."]
    PairedTradeLeg {
        #[doc = "Exact ledger quantity with sign set to signed."]
        amount: CustomAmountMapping,
        #[doc = "Fee charged on this entry, expressed in its own asset."]
        fee: CustomAmountMapping,
    },
    #[doc = r" Managed BTC receipt whose mapped principal is gross before fees."]
    ManagedDeposit {
        #[doc = r" Positive gross receipt."]
        gross_principal: CustomAmountMapping,
        #[doc = r" Complete explicit BTC fee."]
        fee: CustomAmountMapping,
        #[doc = r" Optional Bitcoin transaction ID column for automatic transfer linking."]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        txid: Option<CustomColumnSelector>,
    },
    #[doc = r" Managed BTC send whose mapped principal excludes fees."]
    ManagedWithdrawal {
        #[doc = r" Positive fee-exclusive principal."]
        principal_excluding_fee: CustomAmountMapping,
        #[doc = r" Complete explicit BTC fee."]
        fee: CustomAmountMapping,
        #[doc = r" Optional Bitcoin transaction ID column for automatic transfer linking."]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        txid: Option<CustomColumnSelector>,
    },
    #[doc = r" One completed managed BTC/quote statement transaction."]
    ManagedTrade {
        #[doc = r" Positive gross sold leg."]
        gross_sold: CustomAmountMapping,
        #[doc = r" Positive gross bought leg."]
        gross_bought: CustomAmountMapping,
        #[doc = r" Complete explicit fee in BTC or a declared quote asset."]
        fee: CustomAmountMapping,
    },
}

#[doc = r" Exact source selector, sign, unit and optional quote asset code for one monetary value."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomAmountMapping {
    #[doc = r" Selected column, empty-as-zero fee column, or explicit zero-fee assertion."]
    pub selector: CustomAmountSelector,
    #[doc = r" Required source sign representation."]
    pub sign: CustomAmountSign,
    #[doc = r" Exact source denomination."]
    pub unit: CustomAmountUnit,
    #[doc = r" Declared quote asset code for `quote` or `quote_minor` when the mapping declares multiple quote assets."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[doc = "Rounding of `quote` decimal text that exceeds the quote asset's catalogue precision. Omit to reject over-precise text."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rounding: Option<CustomAmountRounding>,
}

#[doc = "How a `quote` amount reaches the quote asset's catalogue precision."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomAmountRounding {
    #[doc = "Round to the nearest unit, with midpoints away from zero."]
    HalfAwayFromZero,
}

#[doc = r" Closed source of one mapped amount."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomAmountSelector {
    #[doc = r" Select a column with explicit text handling."]
    Column(CustomColumnSelector),
    #[doc = r" Select a fee column whose empty cell explicitly means a zero fee."]
    ColumnOrZero(CustomColumnSelector),
    #[doc = r" Assert that the complete fee is exactly zero."]
    LiteralZero,
}

#[doc = r" Required source sign representation."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomAmountSign {
    #[doc = "Accept either sign on a paired ledger entry."]
    Signed,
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
    #[doc = r" Decimal text in a declared fiat or stablecoin quote currency."]
    Quote,
    #[doc = r" Integer minor units in a declared fiat or stablecoin quote currency."]
    QuoteMinor,
}
