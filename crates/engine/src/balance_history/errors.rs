#![doc = "Calendar, publication, source-read and projection failures for balance history."]

use crate::{JournalReadError, ProjectionError};
use clams_reports::balance_history::{BalanceHistoryError, CalendarError};
use clams_storage_sqlite::api::StorageError;

#[doc = "Failure leaves durable state unchanged and returns no partial report."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum BalanceHistoryReadError {
    #[doc = "Cancellation requested between pages, journals or samples."]
    #[error("balance history calculation cancelled")]
    Cancelled,
    #[doc = "The requested calendar range cannot be sampled."]
    #[error(transparent)]
    Calendar(#[from] CalendarError),
    #[doc = "Publication is missing, stale or unreadable."]
    #[error(transparent)]
    Projection(#[from] ProjectionError),
    #[doc = "A generation page or catalogue read failed."]
    #[error(transparent)]
    Read(#[from] JournalReadError),
    #[doc = "Root evidence or effective journal decoding failed."]
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[doc = "Exact accumulation, account metadata or output projection failed."]
    #[error(transparent)]
    History(#[from] BalanceHistoryError),
}
