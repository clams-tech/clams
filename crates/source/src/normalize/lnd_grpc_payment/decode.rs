#![doc = r" Exact protobuf decoding of one LND gRPC `Payment` row."]

mod attempts;
mod fields;
mod route;

use super::super::{
    DecodedFact, DecodedRecord, ExactAmount, NativePaymentStatus, NormalizeError, PaymentFact,
    SourceLimits, SourceOrdering, SourceRecordId, completion_time, enforce_limit, entity_status,
    invalid, invalid_caused, validate_decoder_version, validate_lnd_payment_attempts,
};
use super::{DATASET, PROTOCOL};
use crate::Cause;
use attempts::decode_attempts;
use fields::{hex32, msat_field, positive_nanos};
use lnd_rs::proto::lnrpc::Payment;
use lnd_rs::proto::lnrpc::payment::PaymentStatus;
use prost::Message;

#[doc = r" Decodes one retained LND gRPC `Payment` row under one explicit offline"]
#[doc = r" decoder contract."]
#[doc = r""]
#[doc = r" The bytes are exact `lnrpc.Payment` protobuf message bytes. The gRPC"]
#[doc = r" transport binding — source version, dataset, payload encoding, and"]
#[doc = r" normalization profile — is enforced by the caller on the retained"]
#[doc = r" envelope; this decoder owns the wire contract and the shared LND payment"]
#[doc = r" semantics."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`NormalizeError`] when the decoder version is unsupported, the"]
#[doc = r" bound is exceeded, or the row is structurally or semantically invalid."]
pub fn decode_lnd_grpc_payment_record(
    bytes: &[u8],
    decoder_version: u32,
    limits: SourceLimits,
) -> Result<DecodedRecord, NormalizeError> {
    validate_decoder_version(decoder_version)?;
    enforce_limit("payload", bytes.len(), limits.max_payload_bytes)?;
    decode_row(bytes, limits)
}

#[doc = r" Decodes one LND gRPC `Payment` row using the shared LND payment semantics."]
#[doc = r""]
#[doc = r" The row is decoded with prost, then the shared LND payment semantics are"]
#[doc = r" read from the decoded attempts: authoritative profile, basic-MPP"]
#[doc = r" consistency and preimage. The payment's principal, fee and status are the"]
#[doc = r" node's own and are not compared with its attempts. Ordinary and basic-MPP success, pending, and failed"]
#[doc = r" payments normalize. AMP, blinded, and custom-channel economics are typed"]
#[doc = r" as unsupported. Rows that are structurally valid but semantically invalid"]
#[doc = r" or unsupported return the matching [`NormalizeError`]."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`NormalizeError`] for malformed wire data, missing identity,"]
#[doc = r" integer overflow, invalid attempts, or an unsupported payment profile."]
pub(super) fn decode_row(
    bytes: &[u8],
    limits: SourceLimits,
) -> Result<DecodedRecord, NormalizeError> {
    let payment = Payment::decode(bytes).map_err(|error| {
        invalid_caused(
            PROTOCOL,
            DATASET,
            "invalid LND payment protobuf wire",
            Cause::from(error),
        )
    })?;
    let payment_index = payment.payment_index;
    if payment_index == 0 {
        return Err(invalid(PROTOCOL, DATASET, "payment_index must be positive"));
    }
    let payment_hash = hex32(&payment.payment_hash)?
        .ok_or_else(|| invalid(PROTOCOL, DATASET, "missing payment_hash"))?;
    let principal = msat_field(payment.value_msat, "value_msat")?;
    let fee = msat_field(payment.fee_msat, "fee_msat")?;
    let gross = ExactAmount::new(principal.into_amount().checked_add(fee.into_amount())?);
    let created_at = positive_nanos(payment.creation_time_ns, "creation_time_ns")?;
    let payment_request = if payment.payment_request.is_empty() {
        None
    } else {
        Some(payment.payment_request.clone())
    };
    let native_status = payment_status(payment.status)?;
    let attempts = decode_attempts(&payment.htlcs, limits)?;
    let semantics = validate_lnd_payment_attempts(&attempts, payment_hash, || {
        hex32(&payment.payment_preimage)
    })?;
    let status = entity_status(native_status);
    if let Some(detail) = semantics.unsupported_detail {
        return Err(NormalizeError::UnsupportedRecord {
            protocol: PROTOCOL,
            dataset: DATASET,
            detail,
        });
    }
    let completed_at = completion_time(native_status, &attempts);
    Ok(DecodedRecord {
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
    })
}

#[doc = r" The native `lnrpc.Payment.status` enum as a shared payment status."]
fn payment_status(status: i32) -> Result<NativePaymentStatus, NormalizeError> {
    match PaymentStatus::try_from(status) {
        Ok(PaymentStatus::InFlight) => Ok(NativePaymentStatus::InFlight),
        Ok(PaymentStatus::Succeeded) => Ok(NativePaymentStatus::Succeeded),
        Ok(PaymentStatus::Failed) => Ok(NativePaymentStatus::Failed),
        Ok(PaymentStatus::Initiated) => Ok(NativePaymentStatus::Initiated),

        _ => Err(invalid(PROTOCOL, DATASET, "unknown payment status")),
    }
}
