#![doc = r" Source-neutral original statements and revisioned interpretations."]
mod records;
mod requests;
use crate::api::StorageError;
use clams_journal::statement::StatementEvent;
pub use records::*;
pub use requests::*;

#[doc = r" Stable review identity for an unaccepted changed row."]
#[doc = r" # Errors"]
#[doc = r" Rejects invalid event fields or encoding failures."]
pub fn conflict_event_id(event: &StatementEvent) -> Result<String, StorageError> {
    use sha2::{Digest, Sha256};
    requests::event_valid(event)?;
    let bytes = serde_json::to_vec(&(&event.archive_id, event.row_number, &event.id))
        .map_err(|e| StorageError::backend("encoding statement conflict identity", e))?;
    Ok(format!("statement-conflict:{:x}", Sha256::digest(bytes)))
}
