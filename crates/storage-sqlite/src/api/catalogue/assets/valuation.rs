#![doc = "Explicit asset pricing policies and optional issuer metadata."]

use clams_ledger::Decimal;

use super::{AssetId, Deserialize, Serialize, StorageError, asset_id, invalid, text};

mod decimal_text;

#[doc = "Pricing instructions independent of asset class; unsupported prices remain unknown."]
#[non_exhaustive]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ValuationPolicy {
    #[doc = "Amounts are already in the asset's own fiat unit."]
    NativeFiat,
    #[doc = "One accounting unit has an explicit fixed value in another asset."]
    FixedQuote {
        #[doc = "Asset in which the fixed price is denominated."]
        #[serde(with = "asset_id")]
        asset: AssetId,
        #[doc = "Nonnegative exact quote-asset units per accounting unit."]
        #[serde(with = "decimal_text")]
        value: Decimal,
    },
    #[doc = "Use an available market-rate provider; missing coverage remains unpriced."]
    RateLookup,
    #[doc = "Use another asset's pricing after an explicit exact unit conversion."]
    RateAlias {
        #[doc = "Asset whose price is used."]
        #[serde(with = "asset_id")]
        base: AssetId,
        #[doc = "Positive exact base-asset units per accounting unit."]
        #[serde(with = "decimal_text")]
        ratio: Decimal,
    },
    #[doc = "No supported pricing path has been declared."]
    Unsupported,
}

impl ValuationPolicy {
    #[doc = "Validates exact fixed prices and alias unit conversions."]
    #[doc = "# Errors"]
    #[doc = "Rejects negative fixed prices or nonpositive alias ratios."]
    pub fn validate(&self) -> Result<(), StorageError> {
        match self {
            Self::FixedQuote { value, .. } if value.is_sign_negative() => {
                Err(invalid("asset fixed quote must be nonnegative"))
            }
            Self::RateAlias { ratio, .. } if *ratio <= Decimal::ZERO => {
                Err(invalid("asset rate alias ratio must be positive"))
            }
            Self::NativeFiat
            | Self::FixedQuote { .. }
            | Self::RateLookup
            | Self::RateAlias { .. }
            | Self::Unsupported => Ok(()),
        }
    }
}

#[doc = "Optional issuer identification for issued assets and securities."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AssetIssuer {
    #[doc = "Stable issuer code."]
    pub code: String,
    #[doc = "Human-readable issuer name."]
    pub name: String,
}

impl AssetIssuer {
    #[doc = "Validates issuer labels without imposing currency or network requirements."]
    #[doc = "# Errors"]
    #[doc = "Rejects empty, untrimmed, control-bearing or oversized issuer text."]
    pub fn validate(&self) -> Result<(), StorageError> {
        text("asset issuer code", &self.code, 64)?;
        text("asset issuer name", &self.name, 512)
    }
}
