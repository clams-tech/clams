#![doc = "Standard Custom import workflow whose account rules come from the connection policy."]

use super::{CustomImportError, CustomImportRequest, CustomStatementPolicy};
use crate::{Engine, EngineRead, StatementEventCorrection, StatementImportReceipt};
use clams_core::custom::{CustomStatementContext, CustomTradeContext};
use clams_journal::statement::{MAX_STATEMENT_EVENT_ID_BYTES, MAX_STATEMENT_ORIGINAL_BYTES};
use clams_source::custom::{CustomQuoteAsset, decode_custom_mapping};
use clams_storage_sqlite::api::{ConnectionKind, ConnectionState, catalogue::AssetClass};

#[doc = r" One fresh Custom import whose account rules come from the connection policy."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct StandardCustomImportRequest {
    #[doc = r" Caller-supplied audit time; source rows determine accounting time."]
    pub imported_at_millis: i64,
    #[doc = r" Exact bounded original CSV bytes."]
    pub original: Vec<u8>,
    #[doc = r" Explicit economic ownership, asset, network and trade binding."]
    pub context: CustomStatementContext,
    #[doc = r" Bounded UTF-8 JSON mapping parsed by the engine."]
    pub mapping_json: String,
    #[doc = r" Exact previous event revisions whose replacement the caller accepts."]
    pub corrections: Vec<StatementEventCorrection>,
}

impl StandardCustomImportRequest {
    #[doc = r" Creates a standard Custom statement import request with no corrections."]
    #[must_use]
    pub fn new(
        imported_at_millis: i64,
        original: Vec<u8>,
        context: CustomStatementContext,
        mapping_json: impl Into<String>,
    ) -> Self {
        Self {
            imported_at_millis,
            original,
            context,
            mapping_json: mapping_json.into(),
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

impl Engine {
    #[doc = r" Imports an active Custom registration whose account rules come from the connection policy."]
    #[doc = r""]
    #[doc = r" Registration establishes adapter identity only. The request independently"]
    #[doc = r" supplies mapping, ownership, BTC and network bindings. A declared quote is resolved"]
    #[doc = r" in the book's catalogue."]
    #[doc = r" This convenience call captures current root authority; exact lost-receipt"]
    #[doc = r" retry uses [`Self::import_custom_statement`] with its low-level request."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns lifecycle, bound, mapping, rule, decode, concurrency, or storage errors."]
    pub fn import_standard_custom_statement(
        &mut self,
        request: &StandardCustomImportRequest,
    ) -> Result<StatementImportReceipt, CustomImportError> {
        let request = self.bind_custom_statement(request)?;
        self.import_validated_custom_statement(&request)
    }

    pub(super) fn bind_custom_statement(
        &self,
        request: &StandardCustomImportRequest,
    ) -> Result<CustomImportRequest, CustomImportError> {
        validate_import_bounds(request)?;
        let read = self.read()?;
        let connection = read.connection(request.context.owned_connection)?.ok_or(
            CustomImportError::Invalid("Custom connection is not registered"),
        )?;
        if connection.kind != ConnectionKind::Custom || connection.state != ConnectionState::Active
        {
            return Err(CustomImportError::Invalid(
                "Custom import requires an active Custom connection",
            ));
        }
        if self
            .store
            .custom_import_network(connection.id)?
            .is_some_and(|network| network != request.context.network)
        {
            return Err(CustomImportError::Invalid(
                "statement network differs from this connection; import it into a separate connection",
            ));
        }
        let mapping = decode_custom_mapping(request.mapping_json.as_bytes())?;
        if request.context.trade.is_some() || !request.context.quote_assets.is_empty() {
            return Err(CustomImportError::Invalid(
                "Custom quote assets come from the mapping's quote_asset or quote_assets",
            ));
        }
        let mut context = request.context.clone();
        if let Some(quote) = &mapping.quote_asset {
            context.trade = Some(bind_quote(&read, quote, &mapping)?);
        }
        for quote in &mapping.quote_assets {
            context
                .quote_assets
                .insert(quote.code.clone(), bind_quote(&read, quote, &mapping)?);
        }
        drop(read);
        let policy = CustomStatementPolicy { context, mapping };
        policy.validate()?;
        Ok(CustomImportRequest {
            imported_at_millis: request.imported_at_millis,
            original: request.original.clone(),
            policy,
            corrections: request.corrections.clone(),
        })
    }
}

fn bind_quote(
    read: &EngineRead<'_>,
    quote: &CustomQuoteAsset,
    mapping: &clams_source::custom::CustomCsvMapping,
) -> Result<CustomTradeContext, CustomImportError> {
    let asset = read
        .asset_by_code(&quote.code)?
        .map(|asset| asset.definition)
        .filter(|asset| {
            matches!(asset.class, AssetClass::Fiat | AssetClass::Stablecoin)
                && asset.unit.as_str() == quote.code
                && mapping.accepts_quote_asset_precision(&quote.code, asset.precision)
        })
        .ok_or_else(|| CustomImportError::InvalidQuoteAsset {
            code: quote.code.clone(),
            precision: quote.precision,
        })?;
    Ok(CustomTradeContext {
        quote_asset: asset.id,
        quote_precision: asset.precision,
    })
}

fn validate_import_bounds(request: &StandardCustomImportRequest) -> Result<(), CustomImportError> {
    if request.original.len() > MAX_STATEMENT_ORIGINAL_BYTES
        || request.mapping_json.len() > clams_source::custom::MAX_CUSTOM_MAPPING_BYTES
    {
        return Err(CustomImportError::Invalid(
            "Custom archive or mapping exceeds input bound",
        ));
    }
    validate_corrections(&request.corrections)
}

impl CustomImportRequest {
    pub(super) fn validate_bounds(&self) -> Result<(), CustomImportError> {
        if self.original.len() > MAX_STATEMENT_ORIGINAL_BYTES {
            return Err(CustomImportError::Invalid(
                "Custom archive exceeds input bound",
            ));
        }
        validate_corrections(&self.corrections)?;
        self.policy.validate()
    }
}

fn validate_corrections(values: &[StatementEventCorrection]) -> Result<(), CustomImportError> {
    if values.iter().any(|correction| {
        correction.event_id.is_empty() || correction.event_id.len() > MAX_STATEMENT_EVENT_ID_BYTES
    }) {
        return Err(CustomImportError::Invalid(
            "Custom corrections exceed input bound",
        ));
    }
    Ok(())
}
