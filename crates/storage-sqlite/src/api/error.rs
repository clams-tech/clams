#![doc = r" The storage error type and its constructors."]

use std::{error::Error, fmt::Display};

use thiserror::Error;

use crate::api::{ConflictKind, QuotedText, catalogue::AssetUser};
use clams_ledger::ConnectionId;

fn revision_text(revision: Option<u64>) -> String {
    revision.map_or_else(|| "absent".to_owned(), |value| value.to_string())
}

#[doc = r" Failures shared by every persistence adapter."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum StorageError {
    #[doc = r" A statement-event revision expectation no longer matches durable state."]
    #[error("{} conflict: expected revision {}, current revision {}", .kind.as_str(), revision_text(*.expected), revision_text(*.actual))]
    Conflict {
        #[doc = r" The kind of durable state that changed."]
        kind: ConflictKind,
        #[doc = r" The expected revision, or absence when `None`."]
        expected: Option<u64>,
        #[doc = r" The current revision, or absence when `None`."]
        actual: Option<u64>,
    },
    #[doc = r" The operation could not acquire the engine within its configured bound."]
    #[error("storage is busy while {operation}")]
    Busy {
        #[doc = r" A safe operation label which never contains record data."]
        operation: &'static str,
    },
    #[doc = r" Another live connection already holds the requested label; a deleted connection frees its label."]
    #[error("connection label \"{}\" is already used by connection {holder}", QuotedText(.label))]
    ConnectionLabelTaken {
        #[doc = r" The requested label."]
        label: String,
        #[doc = r" The live connection that holds it."]
        holder: ConnectionId,
    },
    #[doc = r" Another live sibling account under the same parent already holds the requested label."]
    #[error("account label \"{}\" already exists under the same parent", QuotedText(.label))]
    AccountLabelTaken {
        #[doc = r" The duplicate sibling label."]
        label: String,
    },
    #[doc = r" Something still uses the asset a deletion names."]
    #[error("asset {code} cannot be deleted: {user}")]
    AssetInUse {
        #[doc = r" Code of the asset that was to be deleted."]
        code: String,
        #[doc = r" The first user found."]
        user: AssetUser,
    },
    #[doc = r" A page cursor is corrupt or belongs to another root/query/revision."]
    #[error("invalid or stale {query} cursor; restart pagination")]
    InvalidCursor {
        #[doc = r" The query family which rejected the cursor."]
        query: &'static str,
        #[doc = r" The decoding failure, absent when the cursor decoded but belongs to another query or revision."]
        #[source]
        source: Option<Box<dyn Error + Send + Sync>>,
    },
    #[doc = r" Input exceeded a documented row, byte, or fanout boundary."]
    #[error("{resource} limit exceeded: maximum {maximum}, actual {actual}")]
    LimitExceeded {
        #[doc = r" The bounded resource."]
        resource: &'static str,
        #[doc = r" The configured maximum."]
        maximum: u64,
        #[doc = r" The supplied amount."]
        actual: u64,
    },
    #[doc = r" Input is structurally inconsistent."]
    #[error("invalid storage input: {0}")]
    InvalidInput(String),
    #[doc = r" A required record or dependency was absent."]
    #[error("missing storage dependency: {0}")]
    MissingDependency(String),
    #[doc = r" The root or logical record uses an unsupported format."]
    #[error("unsupported {component} format version {version}")]
    UnsupportedFormat {
        #[doc = r" The versioned component."]
        component: &'static str,
        #[doc = r" The unsupported version."]
        version: u32,
    },
    #[doc = r" Durable bytes or relational invariants are corrupt."]
    #[error("storage corruption: {0}")]
    Corruption(String),
    #[doc = r" An adapter or operating-system operation failed."]
    #[error("storage backend failed while {operation}: {source}")]
    Backend {
        #[doc = r" A safe operation label which never contains record data."]
        operation: &'static str,
        #[doc = r" The original failure."]
        #[source]
        source: Box<dyn Error + Send + Sync>,
    },
}

impl StorageError {
    #[doc = r" Separates data the caller may judge unacceptable from operational failure."]
    #[doc = r""]
    #[doc = r" Malformed, unsupported or oversized data yields `Ok(None)`; every other failure"]
    #[doc = r" propagates unchanged."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the original error when it is not a data-validity rejection."]
    pub fn accepted<T>(result: Result<T, Self>) -> Result<Option<T>, Self> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(
                Self::InvalidInput(_)
                | Self::Corruption(_)
                | Self::UnsupportedFormat { .. }
                | Self::LimitExceeded { .. }
                | Self::InvalidCursor { .. },
            ) => Ok(None),
            Err(other) => Err(other),
        }
    }

    #[doc = r" Builds the error for a cursor which decoded but belongs to another query or revision."]
    #[must_use]
    pub const fn stale_cursor(query: &'static str) -> Self {
        Self::InvalidCursor {
            query,
            source: None,
        }
    }

    #[doc = r" Builds a `map_err` constructor for a cursor which failed to decode, keeping the decoding failure as the source."]
    pub fn undecodable_cursor<E: Error + Send + Sync + 'static>(
        query: &'static str,
    ) -> impl FnOnce(E) -> Self {
        move |source| Self::InvalidCursor {
            query,
            source: Some(Box::new(source)),
        }
    }

    #[doc = r" Builds a `map_err` constructor that rejects input and keeps the failing cause in the message."]
    pub fn invalid_because<E: Display>(message: impl Display) -> impl FnOnce(E) -> Self {
        move |cause| Self::InvalidInput(format!("{message}: {cause}"))
    }

    #[doc = r" Builds a `map_err` constructor that reports corruption and keeps the failing cause in the message."]
    pub fn corrupt_because<E: Display>(message: impl Display) -> impl FnOnce(E) -> Self {
        move |cause| Self::Corruption(format!("{message}: {cause}"))
    }

    #[doc = r" Wraps an adapter error without erasing its source chain."]
    pub fn backend(operation: &'static str, source: impl Error + Send + Sync + 'static) -> Self {
        Self::Backend {
            operation,
            source: Box::new(source),
        }
    }
}

impl From<clams_ledger::RateSourceError> for StorageError {
    fn from(error: clams_ledger::RateSourceError) -> Self {
        Self::InvalidInput(error.to_string())
    }
}
