#![doc = "Custom statement policy: explicit retained mapping and context for one source."]

use crate::StatementEventCorrection;
use clams_core::custom::CustomStatementContext;
use clams_source::custom::{CustomCsvMapping, decode_custom_mapping};
use serde::{Deserialize, Serialize};

#[doc = r" Explicit retained mapping and context for one Custom source."]
#[doc = r""]
#[doc = r" The account rules come from the connection's policy when journals are processed, not from this record."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CustomStatementPolicy {
    #[doc = r" Caller-established ownership, asset, network and trade binding."]
    pub context: CustomStatementContext,
    #[doc = r" Validated declarative mapping retained independently of input formatting."]
    pub mapping: CustomCsvMapping,
}

impl CustomStatementPolicy {
    #[doc = r" Builds a policy from a bounded borrowed mapping."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects an oversized or invalid mapping, an invalid context, and a policy larger than 8 KiB."]
    pub fn new(
        context: CustomStatementContext,
        mapping_json: &[u8],
    ) -> Result<Self, CustomImportError> {
        if mapping_json.len() > clams_source::custom::MAX_CUSTOM_MAPPING_BYTES {
            return Err(CustomImportError::Invalid(
                "Custom mapping exceeds input bound",
            ));
        }
        let policy = Self {
            context,
            mapping: decode_custom_mapping(mapping_json)?,
        };
        policy.validate()?;
        Ok(policy)
    }

    pub(crate) fn validate(&self) -> Result<(), CustomImportError> {
        self.context.validate()?;
        self.mapping.validate()?;
        if let Some(quote) = &self.mapping.quote_asset
            && self.context.trade.as_ref().is_none_or(|binding| {
                !self
                    .mapping
                    .accepts_quote_asset_precision(&quote.code, binding.quote_precision)
            })
        {
            return Err(CustomImportError::InvalidQuoteAsset {
                code: quote.code.clone(),
                precision: quote.precision,
            });
        }
        for quote in &self.mapping.quote_assets {
            if self
                .context
                .quote_assets
                .get(&quote.code)
                .is_none_or(|binding| {
                    !self
                        .mapping
                        .accepts_quote_asset_precision(&quote.code, binding.quote_precision)
                })
            {
                return Err(CustomImportError::InvalidQuoteAsset {
                    code: quote.code.clone(),
                    precision: quote.precision,
                });
            }
        }
        super::prepare::policy_binding(self).map(drop)
    }
}

#[doc = r" One bounded import of an exact CSV file, committed once under its content identity."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct CustomImportRequest {
    #[doc = r" Caller-supplied audit time."]
    pub imported_at_millis: i64,
    #[doc = r" Exact original CSV bytes."]
    pub original: Vec<u8>,
    #[doc = r" Retained mapping, ownership, assets and network."]
    pub policy: CustomStatementPolicy,
    #[doc = r" Exact accepted event replacements; empty authorizes no changes."]
    pub corrections: Vec<StatementEventCorrection>,
}

impl CustomImportRequest {
    #[doc = r" Creates a Custom statement import request with no corrections."]
    #[must_use]
    pub const fn new(
        imported_at_millis: i64,
        original: Vec<u8>,
        policy: CustomStatementPolicy,
    ) -> Self {
        Self {
            imported_at_millis,
            original,
            policy,
            corrections: Vec::new(),
        }
    }

    #[doc = r" Authorizes replacing previously imported events matching `corrections`."]
    #[must_use]
    pub fn with_corrections(mut self, corrections: Vec<StatementEventCorrection>) -> Self {
        self.corrections = corrections;
        self
    }
}

#[doc = r" Custom archival or interpretation failure."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum CustomImportError {
    #[doc = r" Persistent state or compare-and-set failure."]
    #[error(transparent)]
    Storage(#[from] clams_storage_sqlite::api::StorageError),
    #[doc = r" Mapping construction or validation failed before archival."]
    #[error(transparent)]
    Mapping(#[from] clams_source::custom::CustomMappingError),
    #[doc = r" The file failed to decode; nothing was stored."]
    #[error(transparent)]
    Decode(#[from] clams_source::custom::CustomDecodeError),
    #[doc = r" Context or row composition failed."]
    #[error(transparent)]
    Composition(#[from] clams_core::custom::CustomCompositionError),
    #[doc = r" Retained evidence encoding failed."]
    #[error(transparent)]
    Encoding(#[from] serde_json::Error),
    #[doc = r" The retained policy could not be encoded canonically within its archive bound."]
    #[error("Custom policy exceeds archive bound or is not canonical UTF-8")]
    PolicyEncoding(#[from] crate::statement::BoundedEncodeError),
    #[doc = r" The mapping's fiat or stablecoin quote asset does not match a registered book asset with a compatible precision."]
    #[error(
        "Custom mapping requires a registered fiat or stablecoin asset {code} in {code} units compatible with precision {precision}"
    )]
    InvalidQuoteAsset {
        #[doc = r" The quote currency declared by the mapping."]
        code: String,
        #[doc = r" The required precision in the quote currency's accounting unit."]
        precision: u8,
    },
    #[doc = r" A bounded input or correction authority is invalid."]
    #[error("{0}")]
    Invalid(&'static str),
}

impl From<crate::statement::CorrectionError> for CustomImportError {
    fn from(error: crate::statement::CorrectionError) -> Self {
        Self::Invalid(error.message())
    }
}
