#![doc = "A provider connection's durable storage failure, rendered without record data."]

use clams_storage_sqlite::api::StorageError;
use std::borrow::Cow;

#[doc = r" A provider connection's durable storage failure."]
#[doc = r""]
#[doc = r" Its text never enters formatting, because adapter messages can carry record data."]
#[non_exhaustive]
#[derive(Debug)]
pub enum ConnectionStorageFailure {
    #[doc = r" An atomic storage failure."]
    Failed(StorageError),
}

impl ConnectionStorageFailure {
    #[doc = r" The safe message, using `failed` for closed storage failures."]
    pub(crate) fn message(&self, failed: &'static str) -> Cow<'static, str> {
        match self {
            Self::Failed(_) => Cow::Borrowed(failed),
        }
    }
}

impl From<StorageError> for ConnectionStorageFailure {
    fn from(error: StorageError) -> Self {
        Self::Failed(error)
    }
}
