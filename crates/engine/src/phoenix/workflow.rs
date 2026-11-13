#![doc = "Standard Phoenix import workflow whose account rules come from the connection policy."]

use super::{
    PhoenixImportError, PhoenixImportRequest, PhoenixStatementPolicy, PhoenixStatementProducer,
};
use crate::{Engine, StatementEventCorrection, StatementImportReceipt};
use clams_core::phoenix::PhoenixStatementContext;
use clams_journal::statement::{MAX_STATEMENT_EVENT_ID_BYTES, MAX_STATEMENT_ORIGINAL_BYTES};
use clams_storage_sqlite::api::ConnectionState;
use clams_storage_sqlite::api::catalogue::ConnectionSettings;

#[doc = r" One fresh import attempt whose account rules come from the connection policy."]
#[derive(Debug, Clone)]
pub struct StandardPhoenixImportRequest {
    #[doc = r" Explicit producer authority for these exact CSV bytes."]
    pub producer: PhoenixStatementProducer,
    #[doc = r" Caller-supplied audit time; source rows determine accounting time."]
    pub imported_at_millis: i64,
    #[doc = r" Exact bounded original CSV bytes."]
    pub original: Vec<u8>,
    #[doc = r" Explicit economic ownership, BTC binding, network, and export trust."]
    pub context: PhoenixStatementContext,
    #[doc = r" Exact previous event revisions whose replacement the caller accepts."]
    pub corrections: Vec<StatementEventCorrection>,
}

impl Engine {
    #[doc = r" Imports an active Phoenix registration whose account rules come from the connection policy."]
    #[doc = r""]
    #[doc = r" Registration proves only adapter identity. The caller independently"]
    #[doc = r" supplies ownership, network, asset and rule bindings. This"]
    #[doc = r" convenience call captures current authority; exact lost-ack retries use"]
    #[doc = r" [`Self::import_phoenix_statement`] with the complete original request."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns lifecycle, bound, policy, decode, concurrency, or storage errors."]
    pub fn import_standard_phoenix_statement(
        &mut self,
        request: &StandardPhoenixImportRequest,
    ) -> Result<StatementImportReceipt, PhoenixImportError> {
        validate_import_bounds(request)?;
        let read = self.read()?;
        let connection = read.connection(request.context.owned_connection)?.ok_or(
            PhoenixImportError::Invalid("payment-history connection is not registered"),
        )?;
        if connection.kind != request.producer.connection_kind()
            || connection.state != ConnectionState::Active
        {
            return Err(PhoenixImportError::Invalid(
                "payment-history import requires an active connection matching the selected producer",
            ));
        }
        if request.producer == PhoenixStatementProducer::Phoenixd
            && matches!(
                read.connection_configuration(request.context.owned_connection)?
                    .and_then(|record| record.configuration.settings),
                Some(ConnectionSettings::Phoenixd(_))
            )
        {
            return Err(PhoenixImportError::ConnectionUsesNativeSync);
        }
        drop(read);
        let policy = PhoenixStatementPolicy {
            producer: request.producer,
            context: request.context.clone(),
        };
        self.import_validated_phoenix_statement(&PhoenixImportRequest {
            imported_at_millis: request.imported_at_millis,
            original: request.original.clone(),
            policy,
            corrections: request.corrections.clone(),
        })
    }
}

fn validate_import_bounds(
    request: &StandardPhoenixImportRequest,
) -> Result<(), PhoenixImportError> {
    if request.original.len() > MAX_STATEMENT_ORIGINAL_BYTES {
        return Err(PhoenixImportError::Invalid(
            "Phoenix archive exceeds input bound",
        ));
    }
    if request.corrections.iter().any(|correction| {
        correction.event_id.is_empty() || correction.event_id.len() > MAX_STATEMENT_EVENT_ID_BYTES
    }) {
        return Err(PhoenixImportError::Invalid(
            "Phoenix corrections exceed input bound",
        ));
    }
    Ok(())
}

impl PhoenixImportRequest {
    pub(super) fn validate_bounds(&self) -> Result<(), PhoenixImportError> {
        if self.original.len() > MAX_STATEMENT_ORIGINAL_BYTES {
            return Err(PhoenixImportError::Invalid(
                "Phoenix archive exceeds input bound",
            ));
        }
        if self.corrections.iter().any(|correction| {
            correction.event_id.is_empty()
                || correction.event_id.len() > MAX_STATEMENT_EVENT_ID_BYTES
        }) {
            return Err(PhoenixImportError::Invalid(
                "Phoenix policy or corrections exceed input bound",
            ));
        }
        Ok(())
    }
}
