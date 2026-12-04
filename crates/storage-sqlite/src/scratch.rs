#![doc = "Direct access to a backend `SQLite` file outside the storage schema layer."]

pub(crate) mod backend_file;

#[doc = "Failure of a backend file operation."]
#[derive(Debug, thiserror::Error)]
#[error("backend database operation failed")]
pub(crate) struct ScratchError(#[from] rusqlite::Error);
