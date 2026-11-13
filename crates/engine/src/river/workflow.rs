#![doc = r" Current-snapshot application workflows; low-level requests retain exact retry control."]

use crate::{
    Engine, RiverImportError, RiverImportRequest, RiverStatementPolicy, StatementEventCorrection,
    StatementImportReceipt,
};
use clams_core::river::RiverStatementContext;
use clams_journal::statement::{MAX_STATEMENT_EVENT_ID_BYTES, MAX_STATEMENT_ORIGINAL_BYTES};
use clams_storage_sqlite::api::{ConnectionKind, ConnectionState};

#[doc = r" One fresh import attempt under the connection policy's account rules."]
#[derive(Debug, Clone)]
pub struct StandardRiverImportRequest {
    #[doc = r" Caller-supplied audit time; source rows determine accounting time."]
    pub imported_at_millis: i64,
    #[doc = r" Exact bounded original CSV bytes."]
    pub original: Vec<u8>,
    #[doc = r" Explicit economic ownership, asset identities, network and trade bindings."]
    pub context: RiverStatementContext,
    #[doc = r" Exact previous event revisions whose replacement the caller accepts."]
    pub corrections: Vec<StatementEventCorrection>,
}

impl Engine {
    #[doc = r" Imports a registered River account whose account rules come from the connection policy."]
    #[doc = r""]
    #[doc = r" Registration proves only adapter identity. The caller independently supplies"]
    #[doc = r" ownership and asset bindings. Source labels never supply them."]
    #[doc = r" The identity/lifecycle and root revision are read together; archival CAS"]
    #[doc = r" prevents a concurrent change from silently adopting the captured choices."]
    #[doc = r""]
    #[doc = r" Each call starts a fresh archival attempt. Re-importing unchanged provider"]
    #[doc = r" references coalesces their accounting facts, while conflicting references"]
    #[doc = r" remain review evidence unless an exact correction was authorized. For an"]
    #[doc = r" exact operation retry use [`Self::import_river_statement`] with its complete"]
    #[doc = r" original request; this convenience method does not reconstruct old snapshots."]
    #[doc = r" Decode failures may follow successful original-byte retention."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns missing/wrong-kind/deleting connections, resource, policy, source,"]
    #[doc = r" concurrency or persistence errors. No source progress is inferred."]
    pub fn import_standard_river_statement(
        &mut self,
        request: &StandardRiverImportRequest,
    ) -> Result<StatementImportReceipt, RiverImportError> {
        validate_import_bounds(request)?;
        let read = self.read()?;
        let connection =
            read.connection(request.context.owned_connection)?
                .ok_or(RiverImportError::Invalid(
                    "River connection is not registered",
                ))?;
        if connection.kind != ConnectionKind::River || connection.state != ConnectionState::Active {
            return Err(RiverImportError::Invalid(
                "River import requires an active River connection",
            ));
        }
        drop(read);
        let policy = RiverStatementPolicy {
            context: request.context.clone(),
        };
        self.import_river_statement(&RiverImportRequest {
            imported_at_millis: request.imported_at_millis,
            original: request.original.clone(),
            policy,
            corrections: request.corrections.clone(),
        })
    }
}

fn validate_import_bounds(request: &StandardRiverImportRequest) -> Result<(), RiverImportError> {
    if request.original.len() > MAX_STATEMENT_ORIGINAL_BYTES {
        return Err(RiverImportError::Invalid(
            "River archive exceeds input bound",
        ));
    }
    if request
        .corrections
        .iter()
        .any(|correction| correction.event_id.len() > MAX_STATEMENT_EVENT_ID_BYTES)
    {
        return Err(RiverImportError::Invalid(
            "River corrections exceed input bound",
        ));
    }
    Ok(())
}
