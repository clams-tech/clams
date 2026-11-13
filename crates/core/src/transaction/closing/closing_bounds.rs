#![doc = r" Nonallocating bounds before retained closing evidence is expanded."]

use super::{PreparedClosingAdapterFailure, PreparedClosingApplication};
use crate::closing::ClosingProcessingLimits;

pub(super) fn protocol(
    application: PreparedClosingApplication<'_>,
    closing_limits: ClosingProcessingLimits,
) -> Result<(), PreparedClosingAdapterFailure> {
    let max_bytes = closing_limits
        .normalization
        .max_validated_transaction_bytes();
    if application
        .protocol
        .scripts
        .iter()
        .any(|script| script.len() > max_bytes)
    {
        return Err(PreparedClosingAdapterFailure::Limit("protocol scripts"));
    }
    Ok(())
}
