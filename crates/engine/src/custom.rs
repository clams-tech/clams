#![doc = r" Durable bounded Custom CSV import."]

pub(crate) mod identity;
mod model;
mod prepare;
mod workflow;

pub use model::*;
pub use workflow::StandardCustomImportRequest;

use crate::statement::Original;
use crate::statement::import::{self, FileIdentity, ImportPlan};
use crate::{Engine, StatementImportReceipt};
use clams_source::custom::{
    CustomLimits, CustomReviewReason, CustomRowOutcome, decode_custom_statement,
};

pub(super) const CUSTOM_SOURCE: &str = "custom-csv-v1";

impl Engine {
    #[doc = r" Stores the exact original once, parses it once and interprets mapped rows, all in one commit."]
    #[doc = r""]
    #[doc = r" The file is keyed by its content and policy, so importing the identical file again"]
    #[doc = r" changes nothing. Changed facts require explicit current event revisions."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns bounded-input, mapping, decode, composition, rule, or storage errors. A file"]
    #[doc = r" that cannot be decoded stores nothing: no original, no event and no issue."]
    pub fn import_custom_statement(
        &mut self,
        request: &CustomImportRequest,
    ) -> Result<StatementImportReceipt, CustomImportError> {
        request.validate_bounds()?;
        self.import_validated_custom_statement(request)
    }

    pub(super) fn import_validated_custom_statement(
        &mut self,
        request: &CustomImportRequest,
    ) -> Result<StatementImportReceipt, CustomImportError> {
        let policy_binding = prepare::policy_binding(&request.policy)?;
        let identity = request.file_identity(&policy_binding);
        let archive_id = identity.archive_id();
        if request.corrections.is_empty()
            && let Some(receipt) = import::already_imported(&self.store, &archive_id)?
        {
            return Ok(receipt);
        }
        let plan = request.prepare_import(&identity, &archive_id)?;
        Ok(import::commit(&mut self.store, plan)?)
    }
}

impl Engine {
    #[doc = "Shows every selected row and its composed event without modifying the book."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns the same binding, decoding and preparation failures as import."]
    pub fn preview_standard_custom_statement(
        &self,
        request: &StandardCustomImportRequest,
    ) -> Result<crate::StatementPreview, CustomImportError> {
        let request = self.bind_custom_statement(request)?;
        let binding = prepare::policy_binding(&request.policy)?;
        let identity = request.file_identity(&binding);
        Ok(request
            .prepare_import(&identity, &identity.archive_id())?
            .preview()?)
    }
}

impl CustomImportRequest {
    fn file_identity<'a>(&'a self, policy_binding: &'a str) -> FileIdentity<'a> {
        FileIdentity {
            source: CUSTOM_SOURCE,
            wallet: self.policy.context.owned_connection,
            policy_binding,
            original: &self.original,
        }
    }

    fn prepare_import(
        &self,
        identity: &FileIdentity<'_>,
        archive_id: &str,
    ) -> Result<ImportPlan, CustomImportError> {
        let mut mapping = std::borrow::Cow::Borrowed(&self.policy.mapping);
        if let (Some(quote), Some(binding)) = (&mapping.quote_asset, &self.policy.context.trade)
            && quote.precision != binding.quote_precision
            && let Some(quote) = &mut mapping.to_mut().quote_asset
        {
            quote.precision = binding.quote_precision;
        }
        if mapping.quote_assets.iter().any(|quote| {
            self.policy
                .context
                .quote_assets
                .get(&quote.code)
                .is_some_and(|binding| binding.quote_precision != quote.precision)
        }) {
            for quote in &mut mapping.to_mut().quote_assets {
                if let Some(binding) = self.policy.context.quote_assets.get(&quote.code) {
                    quote.precision = binding.quote_precision;
                }
            }
        }
        let statement = decode_custom_statement(&self.original, &mapping, CustomLimits::STANDARD)?;
        let events = prepare::events(self, archive_id, &statement.rows, identity.policy_binding)?;
        let rows = statement
            .rows
            .iter()
            .map(|row| {
                let ambiguous = matches!(
                    &row.outcome,
                    CustomRowOutcome::Review(
                        CustomReviewReason::DuplicateSourceId(_)
                            | CustomReviewReason::DuplicateSourceOccurrence(_)
                    )
                );
                import::source_row(&Original::Custom(Box::new(row.clone())), ambiguous)
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ImportPlan {
            layout_index: statement.layout_index,
            archive: import::archive(identity, self.imported_at_millis),
            original: self.original.clone(),
            rows,
            events,
            now_millis: self.imported_at_millis,
        })
    }
}
