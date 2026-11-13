#![doc = "Validation of Bitcoin observation groups against limits."]
use super::{
    BitcoinGroupError, BitcoinGroupRequest, BitcoinProcessingLimits, BitcoinProcessingScope,
};

pub(super) fn validate_group(
    scope: &BitcoinProcessingScope,
    request: BitcoinGroupRequest<'_>,
    limits: BitcoinProcessingLimits,
) -> Result<(), BitcoinGroupError> {
    if request.observations.is_empty() {
        return Err(BitcoinGroupError::EmptyGroup);
    }
    enforce_limit(
        request.observations.len(),
        limits.max_observations,
        "observations",
    )?;
    if request.prevouts.network() != scope.network()
        || request.ownership.network() != scope.network()
    {
        return Err(BitcoinGroupError::DifferentNetwork);
    }
    if request.ownership.sources() != scope.sources() {
        return Err(BitcoinGroupError::DifferentOwnershipScope);
    }
    let mut bytes = 0;
    let mut claims = 0;
    for observation in request.observations {
        add_bounded(
            &mut bytes,
            observation.transaction.total_size(),
            limits.max_transaction_bytes,
            "transaction_bytes",
        )?;
        add_bounded(
            &mut claims,
            observation.input_purposes.len(),
            limits.max_purpose_claims,
            "purpose_claims",
        )?;
        add_bounded(
            &mut claims,
            observation.output_purposes.len(),
            limits.max_purpose_claims,
            "purpose_claims",
        )?;
    }

    if let Some(actual) = request
        .observations
        .iter()
        .map(|observation| observation.transaction.compute_txid())
        .filter(|actual| *actual != request.txid)
        .min()
    {
        return Err(BitcoinGroupError::DifferentTransaction {
            expected: request.txid,
            actual,
        });
    }
    Ok(())
}

pub(super) fn add_bounded(
    count: &mut usize,
    amount: usize,
    maximum: usize,
    limit: &'static str,
) -> Result<(), BitcoinGroupError> {
    *count = count
        .checked_add(amount)
        .ok_or(BitcoinGroupError::LimitExceeded { limit, maximum })?;
    enforce_limit(*count, maximum, limit)
}

pub(super) const fn enforce_limit(
    actual: usize,
    maximum: usize,
    limit: &'static str,
) -> Result<(), BitcoinGroupError> {
    if actual > maximum {
        Err(BitcoinGroupError::LimitExceeded { limit, maximum })
    } else {
        Ok(())
    }
}
