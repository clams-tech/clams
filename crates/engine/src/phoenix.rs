#![doc = r" Durable bounded Phoenix payment-history import."]

pub(crate) mod identity;
mod model;
mod prepare;
mod workflow;

pub use model::*;
pub use workflow::StandardPhoenixImportRequest;

use crate::statement::Original;
use crate::statement::import::{self, FileIdentity, ImportPlan};
use crate::{Engine, StatementImportReceipt};
use clams_journal::statement::MAX_STATEMENT_ORIGINAL_BYTES;
use clams_source::phoenix::{PhoenixLimits, decode_payment_history};

#[doc = r" Immutable source-family identifier for Phoenix wallet-payment exports."]
pub const PHOENIX_PAYMENT_HISTORY_SOURCE: &str = "phoenix-payment-history-v1";
#[doc = r" Immutable source-family identifier for Phoenixd v0.9.1 successful-payment exports."]
pub const PHOENIXD_PAYMENT_HISTORY_SOURCE: &str = "phoenixd-payment-history-v1";

impl PhoenixStatementProducer {
    pub(crate) const fn source(self) -> &'static str {
        match self {
            Self::Phoenix => PHOENIX_PAYMENT_HISTORY_SOURCE,
            Self::Phoenixd => PHOENIXD_PAYMENT_HISTORY_SOURCE,
        }
    }

    pub(crate) const fn connection_kind(self) -> clams_storage_sqlite::api::ConnectionKind {
        match self {
            Self::Phoenix => clams_storage_sqlite::api::ConnectionKind::Phoenix,
            Self::Phoenixd => clams_storage_sqlite::api::ConnectionKind::Phoenixd,
        }
    }
}

impl Engine {
    #[doc = r" Stores the exact original once, parses it once and interprets Phoenix rows, all in one commit."]
    #[doc = r""]
    #[doc = r" The file is keyed by its content, so importing the identical file again changes nothing."]
    #[doc = r" Changed source facts require explicit prior event revisions."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns bounded-input, decode, composition, encoding, or storage errors. A file that"]
    #[doc = r" cannot be decoded stores nothing: no original, no event and no issue."]
    pub fn import_phoenix_statement(
        &mut self,
        request: &PhoenixImportRequest,
    ) -> Result<StatementImportReceipt, PhoenixImportError> {
        request.validate_bounds()?;
        self.import_validated_phoenix_statement(request)
    }

    pub(super) fn import_validated_phoenix_statement(
        &mut self,
        request: &PhoenixImportRequest,
    ) -> Result<StatementImportReceipt, PhoenixImportError> {
        let policy_binding = prepare::policy_binding(&request.policy)?;
        let identity = FileIdentity {
            source: request.policy.producer.source(),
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
        let statement = decode_payment_history(
            &request.original,
            PhoenixLimits {
                max_bytes: MAX_STATEMENT_ORIGINAL_BYTES,
                max_field_bytes: prepare::MAX_PHOENIX_FIELD_BYTES,
                max_columns: prepare::MAX_PHOENIX_COLUMNS,
            },
        )?;
        let in_file = identity::conflicts(&request.policy.context, &statement.rows)?;
        let events = prepare::events(request, &archive_id, &statement.rows, &in_file)?;
        let rows = statement
            .rows
            .iter()
            .map(|row| {
                let ambiguous = identity::event_id(&request.policy.context, row)
                    .is_some_and(|id| in_file.contains(&id));
                import::source_row(&Original::Phoenix(Box::new(row.clone())), ambiguous)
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
