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
        let identity = FileIdentity {
            source: CUSTOM_SOURCE,
            wallet: request.policy.context.owned_connection,
            policy_binding: &policy_binding,
            original: &request.original,
        };
        let archive_id = identity.archive_id();
        if request.corrections.is_empty()
            && let Some(receipt) = import::already_imported(&self.store, &archive_id)?
        {
            return Ok(receipt);
        }
        let statement = decode_custom_statement(
            &request.original,
            &request.policy.mapping,
            CustomLimits::STANDARD,
        )?;
        let events = prepare::events(request, &archive_id, &statement.rows, &policy_binding)?;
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
        Ok(import::commit(
            &mut self.store,
            ImportPlan {
                archive: import::archive(&identity, request.imported_at_millis),
                original: request.original.clone(),
                rows,
                events,
                now_millis: request.imported_at_millis,
            },
        )?)
    }
}
