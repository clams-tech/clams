#![doc = r" Checked widening and bound checks for archive values."]

use crate::api::StorageError;

#[doc = "Widens a length to the `u64` error fields, saturating on exotic targets."]
pub(super) fn widen(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

#[doc = "Rejects `actual` above `maximum` with a [`StorageError::LimitExceeded`] naming `resource`."]
pub(super) fn check_bound(
    resource: &'static str,
    maximum: usize,
    actual: usize,
) -> Result<(), StorageError> {
    if actual > maximum {
        return Err(StorageError::LimitExceeded {
            resource,
            maximum: widen(maximum),
            actual: widen(actual),
        });
    }
    Ok(())
}
