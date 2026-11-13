#![doc = r" Statement cursor and event record validation."]

use crate::api::StorageError;
use clams_journal::statement::{StatementDisposition, StatementEventRecord};
use clams_ledger::Revision;
use serde::{Deserialize, Serialize};

#[doc = r" Snapshot-bound statement pagination."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StatementCursor {
    #[doc = r" Root identity."]
    #[serde(with = "crate::api::uuid_serde")]
    pub root_id: clams_ledger::Uuid,
    #[doc = r" Committed snapshot revision."]
    pub revision: Revision,
    #[doc = r" Exact collection filter."]
    pub query: String,
    #[doc = r" Final returned event identity."]
    pub after_id: String,
    #[doc = r" Final returned event revision."]
    pub after_revision: Revision,
}

#[doc = r" Validates retained record bounds."]
#[doc = r" # Errors"]
#[doc = r" Rejects invalid IDs, revisions or excessive bytes."]
pub fn validate_event_record(record: &StatementEventRecord) -> Result<(), StorageError> {
    super::requests::event_valid(&record.event)?;
    super::requests::revision_valid(record.revision)?;
    if let StatementDisposition::Endpoint(endpoint) = &record.event.disposition {
        super::requests::derived_endpoint_valid(endpoint, record.revision)?;
    }
    super::requests::bounded(record)
}
