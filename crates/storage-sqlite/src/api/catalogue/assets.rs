#![doc = r" Asset definitions, references and classes."]

use super::{
    AssetId, Deserialize, Revision, Serialize, StorageError, asset_id, canonical_code, invalid,
    revision, text,
};

mod unit;
mod usage;
mod valuation;
pub use unit::AssetUnit;
pub use usage::AssetUser;
pub use valuation::{AssetIssuer, ValuationPolicy};

#[doc = r" Network-qualified external asset identity. Aliases use the same uniqueness domain."]
#[non_exhaustive]
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetReference {
    #[doc = r" Fiat currency identity keyed by its canonical code."]
    Fiat {
        #[doc = r" Canonical fiat currency code in the asset-reference uniqueness domain."]
        code: String,
    },
    #[doc = r" Native asset identity keyed by network and symbol."]
    Native {
        #[doc = r" Network name that scopes the native asset symbol."]
        network: String,
        #[doc = r" Canonical symbol identifying the network's native asset."]
        symbol: String,
    },
    #[doc = r" Token identity keyed by network and native identifier."]
    Token {
        #[doc = r" Network name that scopes the token identity."]
        network: String,
        #[doc = r" Canonical native identity of the token on that network."]
        identity: String,
    },
}
impl AssetReference {
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-input errors for noncanonical fiat codes or empty, oversized, or control-containing network/asset identifiers."]
    pub fn validate(&self) -> Result<(), StorageError> {
        match self {
            Self::Fiat { code } => canonical_code(code),
            Self::Native { network, symbol } => {
                text("asset network", network, 128)?;
                text("asset symbol", symbol, 128)
            }
            Self::Token { network, identity } => {
                text("asset network", network, 128)?;
                text("token identity", identity, 512)
            }
        }
    }
}
#[doc = r" Economic classification consumed by application reporting policy."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetClass {
    #[doc = r" Bitcoin-denominated assets, including native BTC and issued representations."]
    Bitcoin,
    #[doc = r" Government-issued fiat currency."]
    Fiat,
    #[doc = r" Fiat-valued token intended to maintain a stable value."]
    Stablecoin,
    #[doc = r" Physical or other commodity exposure."]
    Commodity,
    #[doc = r" Equity security or ownership interest."]
    Equity,
    #[doc = r" Debt security or bond exposure."]
    Bond,
    #[doc = r" Other explicitly classified asset."]
    Other,
}

impl AssetClass {
    #[doc = "Returns the stable class name used by catalogue commands and exports."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bitcoin => "bitcoin",
            Self::Fiat => "fiat",
            Self::Stablecoin => "stablecoin",
            Self::Commodity => "commodity",
            Self::Equity => "equity",
            Self::Bond => "bond",
            Self::Other => "other",
        }
    }
}
#[doc = r" Typed asset definition, with exact reference aliases and bounded precision."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AssetDefinition {
    #[serde(with = "asset_id")]
    #[doc = r" Stable ledger identity used by journals and reports."]
    pub id: AssetId,
    #[doc = r" Canonical unique code used for display and lookup."]
    pub code: String,
    #[doc = r" Human-readable asset name; it does not replace the canonical code."]
    pub label: String,
    #[doc = r" Exact quantity unit, independent of asset class and source."]
    pub unit: AssetUnit,
    #[doc = r" Decimal places stored in the explicitly named accounting quantity unit."]
    pub precision: u8,
    #[doc = r" Display rounding preference, independent of the native unit."]
    pub display_precision: u8,
    #[doc = r" Economic class consumed by application reporting policy."]
    pub class: AssetClass,
    #[doc = r" Pricing instructions; a policy does not assert that a price source exists."]
    pub valuation_policy: ValuationPolicy,
    #[doc = r" Optional issuer of a security or issued currency."]
    pub issuer: Option<AssetIssuer>,
    #[doc = r" Optional primary source-system identity, independent of economic class."]
    pub reference: Option<AssetReference>,
    #[doc = r" Sorted unique alternate references; the primary must not be repeated."]
    pub aliases: Vec<AssetReference>,
}
impl AssetDefinition {
    #[doc = "Whether this asset has a three-letter fiat code, currency units, precision two and native-fiat valuation."]
    #[must_use]
    pub fn is_reporting_fiat(&self) -> bool {
        self.class == AssetClass::Fiat
            && clams_ledger::is_fiat_currency_code(&self.code)
            && self.precision == 2
            && self.unit.as_str() == self.code
            && matches!(self.valuation_policy, ValuationPolicy::NativeFiat)
    }

    #[doc = r" Constructs the reporting fiat asset `id` for the three-letter currency `code`: currency"]
    #[doc = r" units at precision two, valued natively, referenced by its code."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error when `code` is not an uppercase three-letter fiat currency code."]
    pub fn reporting_fiat(id: AssetId, code: &str) -> Result<Self, StorageError> {
        let definition = Self {
            id,
            code: code.to_owned(),
            label: code.to_owned(),
            class: AssetClass::Fiat,
            unit: code.parse()?,
            precision: 2,
            display_precision: 2,
            valuation_policy: ValuationPolicy::NativeFiat,
            issuer: None,
            reference: Some(AssetReference::Fiat {
                code: code.to_owned(),
            }),
            aliases: Vec::new(),
        };
        definition.validate()?;
        if !definition.is_reporting_fiat() {
            return Err(invalid(format!("{code} is not a fiat currency code")));
        }
        Ok(definition)
    }

    #[doc = r" Canonical code of the single Bitcoin accounting asset across source networks."]
    pub const BITCOIN_CODE: &str = "BTC";

    #[doc = r" Constructs the built-in Bitcoin asset in fractional satoshis."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error if the built-in definition is invalid."]
    pub fn bitcoin() -> Result<Self, StorageError> {
        Ok(Self {
            id: "00000000-0000-4000-8000-00000000b7c0"
                .parse()
                .map_err(|error| invalid(format!("built-in Bitcoin identity: {error}")))?,
            code: Self::BITCOIN_CODE.to_owned(),
            label: "Bitcoin".to_owned(),
            unit: "sat".parse()?,
            precision: 3,
            display_precision: 3,
            class: AssetClass::Bitcoin,
            valuation_policy: ValuationPolicy::RateLookup,
            issuer: None,
            reference: None,
            aliases: Vec::new(),
        })
    }

    #[doc = r" Canonical code of the Liquid Bitcoin asset a Liquid connection's first sync registers."]
    pub const LIQUID_BITCOIN_CODE: &str = "L-BTC";

    #[doc = r" Constructs one Liquid network's L-BTC in fractional satoshis, priced as Bitcoin."]
    #[doc = r""]
    #[doc = r" `reference` names the network's policy asset."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error if the built-in Bitcoin identity is invalid."]
    pub fn liquid_bitcoin(id: AssetId, reference: AssetReference) -> Result<Self, StorageError> {
        Ok(Self {
            id,
            code: Self::LIQUID_BITCOIN_CODE.to_owned(),
            label: "Liquid Bitcoin".to_owned(),
            unit: "sat".parse()?,
            precision: 3,
            display_precision: 3,
            class: AssetClass::Bitcoin,
            valuation_policy: ValuationPolicy::RateAlias {
                base: Self::bitcoin()?.id,
                ratio: clams_ledger::Decimal::ONE,
            },
            issuer: None,
            reference: Some(reference),
            aliases: Vec::new(),
        })
    }

    #[doc = r" Returns the explicit unit used for exact quantities in reports."]
    #[must_use]
    pub fn report_unit(&self) -> &str {
        self.unit.as_str()
    }

    #[doc = r" Returns whether this validated catalogue definition denotes native BTC."]
    #[must_use]
    pub fn is_native_bitcoin(&self) -> bool {
        self.class == AssetClass::Bitcoin
            && self.precision == 3
            && self.code == Self::BITCOIN_CODE
            && self.unit.as_str() == "sat"
            && self.reference.is_none()
    }

    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-input errors for invalid codes, labels or precision, excessive aliases, or aliases that are unordered, duplicate, or repeat the primary reference."]
    pub fn validate(&self) -> Result<(), StorageError> {
        canonical_code(&self.code)?;
        text("asset label", &self.label, 512)?;
        if let Some(reference) = &self.reference {
            reference.validate()?;
        }
        self.valuation_policy.validate()?;
        if let Some(issuer) = &self.issuer {
            issuer.validate()?;
        }
        self.validate_bitcoin()?;
        clams_ledger::Amount::zero(self.precision).map_err(|e| invalid(e.to_string()))?;
        if self.display_precision > self.precision || self.aliases.len() > 128 {
            return Err(invalid("asset precision or alias bound exceeded"));
        }
        self.validate_aliases()
    }

    fn validate_bitcoin(&self) -> Result<(), StorageError> {
        if self.code == Self::BITCOIN_CODE
            && (!self.is_native_bitcoin()
                || self.valuation_policy != ValuationPolicy::RateLookup
                || self.issuer.is_some()
                || !self.aliases.is_empty())
        {
            return Err(invalid(
                "Bitcoin uses sat at precision 3, class bitcoin and rate-lookup valuation without an issuer or source references; edit only its label or display precision",
            ));
        }
        Ok(())
    }

    fn validate_aliases(&self) -> Result<(), StorageError> {
        if self.aliases.windows(2).any(|pair| {
            pair.first()
                .zip(pair.get(1))
                .is_some_and(|(left, right)| left >= right)
        }) || self
            .reference
            .as_ref()
            .is_some_and(|reference| self.aliases.contains(reference))
        {
            return Err(invalid(
                "asset aliases must be unique, ordered and distinct from primary",
            ));
        }
        self.aliases.iter().try_for_each(AssetReference::validate)
    }
}

#[doc = r" Asset definition and revision."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AssetRecord {
    #[doc = r" Current typed definition for the stable ledger asset identity."]
    pub definition: AssetDefinition,
    #[doc = r" Positive per-asset revision, advanced by each replacement."]
    pub revision: Revision,
}
impl AssetRecord {
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-input errors for an invalid asset definition or a zero/out-of-range revision."]
    pub fn validate(&self) -> Result<(), StorageError> {
        self.definition.validate()?;
        revision(self.revision)
    }
}
