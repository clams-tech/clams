#![doc = "Native LND payment status and successful totals."]
use super::{
    DatasetKind, DecodedAttempt, EntityStatus, ExactAmount, Map, NativeAttemptProfile,
    NativeAttemptStatus, NormalizeError, SourceProtocol, Timestamp, Value, invalid,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NativePaymentStatus {
    Initiated,
    InFlight,
    Succeeded,
    Failed,
}

pub(super) fn payment_status(
    object: &Map<String, Value>,
) -> Result<NativePaymentStatus, NormalizeError> {
    match object.get("status").and_then(Value::as_str) {
        Some("INITIATED") => Ok(NativePaymentStatus::Initiated),
        Some("IN_FLIGHT") => Ok(NativePaymentStatus::InFlight),
        Some("SUCCEEDED") => Ok(NativePaymentStatus::Succeeded),
        Some("FAILED") => Ok(NativePaymentStatus::Failed),
        _ => Err(invalid_record("unknown payment status")),
    }
}

pub(super) const fn entity_status(status: NativePaymentStatus) -> EntityStatus {
    match status {
        NativePaymentStatus::Initiated | NativePaymentStatus::InFlight => EntityStatus::Pending,
        NativePaymentStatus::Succeeded => EntityStatus::Complete,
        NativePaymentStatus::Failed => EntityStatus::Failed,
    }
}

pub(super) fn successful_count(attempts: &[DecodedAttempt]) -> Result<usize, NormalizeError> {
    attempts
        .iter()
        .filter(|attempt| attempt.native_status == NativeAttemptStatus::Succeeded)
        .try_fold(0_usize, |count, _| count.checked_add(1))
        .ok_or_else(|| invalid_record("successful attempt count overflow"))
}

pub(super) fn authoritative_payment_profile(
    attempts: &[DecodedAttempt],
    payment_hash: [u8; 32],
) -> Result<Option<NativeAttemptProfile>, NormalizeError> {
    let mut profile = None;
    for attempt in attempts
        .iter()
        .filter(|attempt| attempt.native_status != NativeAttemptStatus::Failed)
    {
        if attempt.profile == NativeAttemptProfile::Amp && attempt.amp_set_id != Some(payment_hash)
        {
            return Err(invalid_record("AMP set ID disagrees with payment hash"));
        }
        if profile.is_some_and(|known| known != attempt.profile) {
            return Err(invalid_record("mixed active payment-attempt profiles"));
        }
        profile = Some(attempt.profile);
    }
    Ok(profile)
}

pub(super) fn validate_mpp(
    attempts: &[DecodedAttempt],
) -> Result<(Option<[u8; 32]>, Option<ExactAmount>), NormalizeError> {
    let mut expected = None;
    let mut active = attempts
        .iter()
        .filter(|attempt| attempt.native_status != NativeAttemptStatus::Failed);
    let active_count = active.clone().count();
    for attempt in active.clone() {
        let evidence = attempt
            .fact
            .payment_address
            .zip(attempt.fact.mpp_total_amount);
        if let Some(evidence) = evidence {
            if expected.is_some_and(|known| known != evidence) {
                return Err(invalid_record("inconsistent basic-MPP records"));
            }
            expected = Some(evidence);
        }
    }
    if (active_count > 1 || expected.is_some())
        && active.any(|attempt| attempt.fact.payment_address.is_none())
    {
        return Err(invalid_record("multipart attempt lacks MPP record"));
    }
    Ok(expected.map_or((None, None), |(address, total)| {
        (Some(address), Some(total))
    }))
}

pub(super) fn validated_preimage(
    native: Option<[u8; 32]>,
    attempts: &[DecodedAttempt],
    successful: usize,
) -> Result<Option<[u8; 32]>, NormalizeError> {
    if successful == 0 {
        if native.is_none() || native == Some([0_u8; 32]) {
            return Ok(None);
        }
        return Err(invalid_record("payment without success has preimage"));
    }
    let preimage = native.ok_or_else(|| invalid_record("successful payment lacks preimage"))?;
    if attempts.iter().any(|attempt| {
        attempt.native_status == NativeAttemptStatus::Succeeded
            && attempt.fact.preimage != Some(preimage)
    }) {
        return Err(invalid_record("successful attempt preimages disagree"));
    }
    Ok(Some(preimage))
}

pub(super) fn validated_amp_preimage(
    native: Option<[u8; 32]>,
    attempts: &[DecodedAttempt],
    successful: usize,
) -> Result<Option<[u8; 32]>, NormalizeError> {
    if successful == 0 {
        if native.is_none() || native == Some([0_u8; 32]) {
            return Ok(None);
        }
        return Err(invalid_record("AMP payment without success has preimage"));
    }
    let preimage = native.ok_or_else(|| invalid_record("successful AMP payment lacks preimage"))?;
    if attempts.iter().any(|attempt| {
        attempt.native_status == NativeAttemptStatus::Succeeded
            && attempt.fact.preimage == Some(preimage)
    }) {
        Ok(Some(preimage))
    } else {
        Err(invalid_record(
            "AMP aggregate preimage is not a successful child preimage",
        ))
    }
}

pub(super) fn completion_time(
    status: NativePaymentStatus,
    attempts: &[DecodedAttempt],
) -> Option<Timestamp> {
    if status != NativePaymentStatus::Succeeded {
        return None;
    }
    attempts
        .iter()
        .filter(|attempt| attempt.native_status == NativeAttemptStatus::Succeeded)
        .filter_map(|attempt| attempt.fact.resolved_at)
        .max()
}

pub(super) fn native_hex_32(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<[u8; 32]>, NormalizeError> {
    let Some(value) = object.get(field) else {
        return Ok(None);
    };
    let Some(text) = value.as_str() else {
        return Err(invalid_record(&format!("invalid hex field {field}")));
    };
    if text.is_empty() {
        return Ok(None);
    }
    if text.len() != 64 {
        return Err(invalid_record(&format!("invalid hex field {field}")));
    }
    let bytes = crate::bytes32::decode_hex(text)
        .ok_or_else(|| invalid_record(&format!("invalid hex field {field}")))?;
    Ok(Some(bytes))
}

fn invalid_record(detail: &str) -> NormalizeError {
    invalid(SourceProtocol::Lnd, DatasetKind::Payments, detail)
}
