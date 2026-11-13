#![doc = "Processing bound checks for transaction requests."]
use super::{TransactionProcessingLimits, TransactionRequest, TransactionReview};

pub(super) fn check(
    request: &TransactionRequest<'_>,
    limits: TransactionProcessingLimits,
) -> Result<(), TransactionReview> {
    enforce(
        request.channels.len(),
        limits.max_native_records,
        "native_records",
    )?;
    enforce(0, limits.max_native_record_bytes, "native_record_bytes")?;
    enforce(0, limits.max_native_bytes, "native_bytes")?;
    enforce(0, limits.max_transaction_bytes, "transaction_bytes")?;
    enforce(
        request.observations.len(),
        limits.bitcoin.max_observations(),
        "observations",
    )?;

    enforce(
        request.prevouts.records().len(),
        limits.bitcoin.max_evidence_refs(),
        "prevout_records",
    )?;
    enforce(
        request.prevouts.spent_records().len(),
        limits.bitcoin.max_evidence_refs(),
        "spent_output_records",
    )?;
    enforce(
        request.spends.sets().len(),
        limits.bitcoin.spends().max_input_sets(),
        "spend_sets",
    )?;

    let mut references = 0;
    for amount in [
        3,
        request.observations.len(),
        request.prevouts.records().len(),
        request.prevouts.spent_records().len(),
        request.channels.len(),
    ] {
        add(
            &mut references,
            amount,
            limits.bitcoin.max_evidence_refs(),
            "evidence_refs",
        )?;
    }
    let mut candidates = 0;
    for set in request.spends.sets() {
        add(
            &mut candidates,
            set.candidates().len(),
            limits.bitcoin.spends().max_candidates(),
            "spend_candidates",
        )?;
        add(
            &mut references,
            set.candidates().len(),
            limits.bitcoin.max_evidence_refs(),
            "evidence_refs",
        )?;
    }
    let mut native_bytes = 0;
    for channel in request.channels {
        enforce(
            channel.payload.bytes.len(),
            limits.max_native_record_bytes,
            "native_record_bytes",
        )?;
        add(
            &mut native_bytes,
            channel.payload.bytes.len(),
            limits.max_native_bytes,
            "native_bytes",
        )?;
    }
    transaction_bounds(request, limits, references)
}

fn transaction_bounds(
    request: &TransactionRequest<'_>,
    limits: TransactionProcessingLimits,
    mut references: usize,
) -> Result<(), TransactionReview> {
    let mut transaction_bytes = 0;
    let mut group_bytes = 0;
    let mut purpose_claims = 0;
    for observation in request.observations {
        let size = observation.transaction().total_size();
        enforce(
            size,
            limits.bitcoin.normalization().max_transaction_bytes(),
            "observation_bytes",
        )?;
        add(
            &mut transaction_bytes,
            size,
            limits.max_transaction_bytes,
            "transaction_bytes",
        )?;
        add(
            &mut group_bytes,
            size,
            limits.bitcoin.max_transaction_bytes(),
            "group_transaction_bytes",
        )?;
        add(
            &mut purpose_claims,
            observation.input_purposes().len(),
            limits.bitcoin.max_purpose_claims(),
            "purpose_claims",
        )?;
        add(
            &mut purpose_claims,
            observation.output_purposes().len(),
            limits.bitcoin.max_purpose_claims(),
            "purpose_claims",
        )?;
        add(
            &mut references,
            observation.input_purposes().len(),
            limits.bitcoin.max_evidence_refs(),
            "evidence_refs",
        )?;
        add(
            &mut references,
            observation.output_purposes().len(),
            limits.bitcoin.max_evidence_refs(),
            "evidence_refs",
        )?;
    }
    for record in request.prevouts.records() {
        add(
            &mut transaction_bytes,
            record.transaction().total_size(),
            limits.max_transaction_bytes,
            "transaction_bytes",
        )?;
    }
    Ok(())
}

const fn enforce(
    actual: usize,
    maximum: usize,
    limit: &'static str,
) -> Result<(), TransactionReview> {
    if maximum == 0 || actual > maximum {
        Err(TransactionReview::LimitExceeded { limit, maximum })
    } else {
        Ok(())
    }
}

fn add(
    count: &mut usize,
    amount: usize,
    maximum: usize,
    limit: &'static str,
) -> Result<(), TransactionReview> {
    *count = count
        .checked_add(amount)
        .ok_or(TransactionReview::LimitExceeded { limit, maximum })?;
    enforce(*count, maximum, limit)
}
