#![doc = "Bound checks for cooperative closing processing."]
use super::{ClosingAudit, ClosingFailure, ClosingProcessingLimits, ClosingRequest};
use crate::channel_close::CloseBounds;

pub(super) fn validate_bounds(
    request: ClosingRequest<'_>,
    limits: ClosingProcessingLimits,
) -> Result<(), ClosingFailure> {
    let max_bytes = limits.normalization.max_validated_transaction_bytes();
    let shared = CloseBounds {
        transaction: request.transaction,
        spends: request.spends,
        purpose_claims: [
            request.input_purposes.len(),
            request.output_purposes.len(),
            0,
        ],
    };
    if request.ownership.sources().wallets().len() > limits.normalization.max_evidence_refs()
        || !shared.within(limits)
        || request
            .protocol
            .scripts
            .iter()
            .any(|script| script.len() > max_bytes)
    {
        return Err(ClosingFailure::Limit);
    }
    Ok(())
}

pub(super) fn within_limits(audit: &ClosingAudit, limits: ClosingProcessingLimits) -> bool {
    let (Some(retained), Some(spends)) = (&audit.retained, &audit.spends) else {
        return false;
    };
    let max_bytes = limits.normalization.max_validated_transaction_bytes();
    CloseBounds {
        transaction: &retained.transaction,
        spends,
        purpose_claims: [
            retained.input_purposes.len(),
            retained.output_purposes.len(),
            0,
        ],
    }
    .within(limits)
        && retained
            .protocol
            .scripts
            .iter()
            .all(|script| script.len() <= max_bytes)
        && limits.normalization.admits(audit.normalization.as_ref())
}
