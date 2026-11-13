#![doc = r" Storage errors for journal artifact corruption and exceeded limits."]

use super::StorageError;

pub(super) fn artifact_error(error: impl std::fmt::Display) -> StorageError {
    StorageError::Corruption(format!("journal artifact: {error}"))
}
pub(super) const fn limit(resource: &'static str, maximum: u64, actual: u64) -> StorageError {
    StorageError::LimitExceeded {
        resource,
        maximum,
        actual,
    }
}
