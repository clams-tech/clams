#![doc = "Normalization of LND payments."]
use super::{
    DatasetKind, DecodedFact, DecodedRecord, ExactAmount, Map, NativeAttemptProfile,
    NormalizeError, PaymentFact, STANDARD, SourceLimits, SourceOrdering, SourceProtocol,
    SourceRecordId, Value, authoritative_payment_profile, completion_time,
    decode_lnd_payment_attempts, entity_status, invalid, native_hex_32, native_msat, native_u64,
    optional_nanos, payment_status, successful_count, validate_mpp, validated_amp_preimage,
    validated_preimage,
};
use base64::Engine as _;

pub(super) const AMP_PAYMENT_DETAIL: &str = "AMP outgoing payment aggregate";
pub(super) const BLINDED_PAYMENT_DETAIL: &str = "blinded outgoing payment aggregate";
pub(super) const CUSTOM_CHANNEL_PAYMENT_DETAIL: &str = "custom-channel outgoing payment aggregate";

pub(super) struct ValidatedLndPayment {
    pub(super) unsupported_detail: Option<&'static str>,
    pub(super) decoded: Option<DecodedRecord>,
}

pub(super) fn decode_lnd_payment(
    object: &Map<String, Value>,
    limits: SourceLimits,
) -> Result<DecodedRecord, NormalizeError> {
    let validated = validate_lnd_payment_native(object, limits)?;
    match (validated.decoded, validated.unsupported_detail) {
        (Some(decoded), None) => Ok(decoded),
        (None, Some(detail)) => Err(unsupported(detail)),
        _ => Err(invalid_record("inconsistent payment validation result")),
    }
}

pub(super) fn validate_lnd_payment_native(
    object: &Map<String, Value>,
    limits: SourceLimits,
) -> Result<ValidatedLndPayment, NormalizeError> {
    let payment_index = native_u64(object, "payment_index")?;
    if payment_index == 0 {
        return Err(invalid_record("payment_index must be positive"));
    }
    let payment_hash = native_hex_32(object, "payment_hash")?
        .ok_or_else(|| invalid_record("missing payment_hash"))?;
    let principal = native_msat(object, "value_msat")?;
    let fee = native_msat(object, "fee_msat")?;
    let gross = ExactAmount::new(principal.into_amount().checked_add(fee.into_amount())?);
    let created_at = optional_nanos(object, "creation_time_ns")?
        .ok_or_else(|| invalid_record("creation_time_ns must be positive"))?;
    validate_first_hop_custom_records(object)?;
    let payment_request = optional_string(object, "payment_request")?;
    let native_status = payment_status(object)?;
    let attempts = decode_lnd_payment_attempts(object, limits)?;
    let semantics = validate_lnd_payment_attempts(&attempts, payment_hash, || {
        native_hex_32(object, "payment_preimage")
    })?;
    let status = entity_status(native_status);
    if semantics.unsupported_detail.is_some() {
        return Ok(ValidatedLndPayment {
            unsupported_detail: semantics.unsupported_detail,
            decoded: None,
        });
    }
    let completed_at = completion_time(native_status, &attempts);
    let decoded = DecodedRecord {
        source_id: SourceRecordId::new(&format!("lnd-payment-index:{payment_index}"))?,
        source_order: Some(SourceOrdering::Monotonic(payment_index)),
        source_event_time: completed_at.or(Some(created_at)),
        fact: DecodedFact::Payment(PaymentFact {
            payment_index: Some(payment_index),
            payment_hash,
            payment_address: semantics.payment_address,
            group_id: None,
            principal,
            fee,
            gross,
            created_at,
            completed_at,
            status,
            preimage: semantics.preimage,
            payment_request,
            description: None,
            label: None,
            attempts: attempts.into_iter().map(|attempt| attempt.fact).collect(),
        }),
    };
    Ok(ValidatedLndPayment {
        unsupported_detail: None,
        decoded: Some(decoded),
    })
}

#[doc = r" Attempt-derived semantics shared by the LND REST JSON and gRPC payment decoders."]
pub(super) struct LndPaymentAttemptSemantics {
    pub(super) payment_address: Option<[u8; 32]>,
    pub(super) preimage: Option<[u8; 32]>,
    pub(super) unsupported_detail: Option<&'static str>,
}

#[doc = r" Reads the attempt-derived semantics of a payment: its profile, basic-MPP record and preimage."]
#[doc = r" The payment's own principal, fee and status are taken as the node reports them and are not"]
#[doc = r" compared with its attempts."]
#[doc = r""]
#[doc = r" `native_preimage` reads the encoding-specific preimage field only after"]
#[doc = r" the attempt checks have passed."]
pub(super) fn validate_lnd_payment_attempts(
    attempts: &[super::DecodedAttempt],
    payment_hash: [u8; 32],
    native_preimage: impl FnOnce() -> Result<Option<[u8; 32]>, NormalizeError>,
) -> Result<LndPaymentAttemptSemantics, NormalizeError> {
    let profile = authoritative_payment_profile(attempts, payment_hash)?;
    let custom_channel = attempts
        .iter()
        .any(|attempt| attempt.unsupported_custom_channel);
    let (payment_address, _) = if profile == Some(NativeAttemptProfile::Blinded) {
        (None, None)
    } else {
        validate_mpp(attempts)?
    };
    let successful = successful_count(attempts)?;
    let preimage = if profile == Some(NativeAttemptProfile::Amp) {
        validated_amp_preimage(native_preimage()?, attempts, successful)?
    } else {
        validated_preimage(native_preimage()?, attempts, successful)?
    };
    Ok(LndPaymentAttemptSemantics {
        payment_address,
        preimage,
        unsupported_detail: unsupported_detail(attempts, custom_channel),
    })
}

pub(super) fn unsupported_detail(
    attempts: &[super::DecodedAttempt],
    custom_channel: bool,
) -> Option<&'static str> {
    if attempts
        .iter()
        .any(|attempt| attempt.profile == NativeAttemptProfile::Amp)
    {
        Some(AMP_PAYMENT_DETAIL)
    } else if attempts
        .iter()
        .any(|attempt| attempt.profile == NativeAttemptProfile::Blinded)
    {
        Some(BLINDED_PAYMENT_DETAIL)
    } else if custom_channel {
        Some(CUSTOM_CHANNEL_PAYMENT_DETAIL)
    } else {
        None
    }
}

fn optional_string(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<String>, NormalizeError> {
    match object.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if value.is_empty() => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(invalid_record(&format!("invalid string {field}"))),
    }
}

#[doc = r" Whether text is the canonical decimal rendering of a `u64` (no sign, no leading zeros)."]
fn is_canonical_decimal(text: &str) -> bool {
    let canonical_shape = !text.is_empty()
        && text.bytes().all(|byte| byte.is_ascii_digit())
        && (text == "0" || !text.starts_with('0'));
    canonical_shape && text.len() <= 20 && (text.len() < 20 || text <= "18446744073709551615")
}

fn validate_first_hop_custom_records(object: &Map<String, Value>) -> Result<(), NormalizeError> {
    let Some(value) = object.get("first_hop_custom_records") else {
        return Ok(());
    };
    let records = value
        .as_object()
        .ok_or_else(|| invalid_record("first_hop_custom_records must be an object"))?;
    for (key, value) in records {
        let canonical_key = is_canonical_decimal(key);
        let valid_value = value.as_str().is_some_and(|encoded| {
            STANDARD.decode(encoded).is_ok() || crate::bytes32::decode_hex_vec(encoded).is_some()
        });
        if !canonical_key || !valid_value {
            return Err(invalid_record("invalid first_hop_custom_records entry"));
        }
    }
    Ok(())
}

fn invalid_record(detail: &str) -> NormalizeError {
    invalid(SourceProtocol::Lnd, DatasetKind::Payments, detail)
}

const fn unsupported(detail: &'static str) -> NormalizeError {
    NormalizeError::UnsupportedRecord {
        protocol: SourceProtocol::Lnd,
        dataset: DatasetKind::Payments,
        detail,
    }
}
