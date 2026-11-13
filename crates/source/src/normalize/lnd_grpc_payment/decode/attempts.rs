#![doc = r" Native HTLC attempt decoding for one protobuf payment."]

use super::super::super::{
    DecodedAttempt, EntityStatus, NativeAttemptStatus, NormalizeError, PaymentAttemptFact,
    SourceLimits, invalid, resolved_time_core, validate_attempt_preimage_bytes,
};
use super::super::{DATASET, PROTOCOL};
use super::fields::{optional_nanos, positive_nanos};
use super::route::decode_route;
use lnd_rs::proto::lnrpc::HtlcAttempt;
use lnd_rs::proto::lnrpc::htlc_attempt::HtlcStatus;
use std::collections::BTreeMap;

#[doc = r" Decodes the bounded set of HTLC attempts of one payment."]
pub(super) fn decode_attempts(
    htlcs: &[HtlcAttempt],
    limits: SourceLimits,
) -> Result<Vec<DecodedAttempt>, NormalizeError> {
    let mut hop_count = 0_usize;
    let mut by_id = BTreeMap::new();
    for htlc in htlcs {
        let attempt_id = htlc.attempt_id;
        if by_id.contains_key(&attempt_id) {
            return Err(invalid(PROTOCOL, DATASET, "duplicate payment attempt_id"));
        }
        let Some(route) = &htlc.route else {
            return Err(invalid(
                PROTOCOL,
                DATASET,
                "payment htlc route must be present",
            ));
        };
        hop_count = hop_count
            .checked_add(route.hops.len())
            .ok_or_else(|| invalid(PROTOCOL, DATASET, "payment route hop count overflow"))?;
        if hop_count > limits.max_edges {
            return Err(NormalizeError::LimitExceeded {
                resource: "payment route hops",
                actual: u64::try_from(hop_count).unwrap_or(u64::MAX),
                limit: u64::try_from(limits.max_edges).unwrap_or(u64::MAX),
            });
        }
        let attempt = decode_attempt(htlc, attempt_id)?;
        by_id.insert(attempt_id, attempt);
    }
    Ok(by_id.into_values().collect())
}

#[doc = r" Decodes one HTLC attempt, reusing shared route, profile, preimage and time rules."]
fn decode_attempt(htlc: &HtlcAttempt, attempt_id: u64) -> Result<DecodedAttempt, NormalizeError> {
    let route = htlc
        .route
        .as_ref()
        .ok_or_else(|| invalid(PROTOCOL, DATASET, "payment htlc route must be present"))?;
    let decoded_route = decode_route(route)?;
    let started_at = positive_nanos(htlc.attempt_time_ns, "attempt_time_ns")?;
    let native_status = attempt_status(htlc.status)?;
    let resolved_at = resolved_time_core(
        optional_nanos(htlc.resolve_time_ns)?,
        native_status,
        started_at,
    )?;
    let final_evidence = decoded_route.final_evidence;
    let preimage = validate_attempt_preimage_bytes(
        (!htlc.preimage.is_empty()).then_some(htlc.preimage.as_slice()),
        native_status,
    )?;
    Ok(DecodedAttempt {
        fact: PaymentAttemptFact {
            attempt_id,
            principal: decoded_route.principal,
            fee: decoded_route.fee,
            gross: decoded_route.gross,
            started_at,
            resolved_at,
            status: attempt_entity_status(native_status),
            preimage,
            payment_address: final_evidence.payment_address,
            mpp_total_amount: final_evidence.mpp_total_amount,
            first_hop_channel: decoded_route.first_hop_channel,
        },
        native_status,
        profile: final_evidence.profile,
        amp_set_id: final_evidence.amp_set_id,
        unsupported_custom_channel: decoded_route.unsupported_custom_channel,
    })
}

#[doc = r" The native HTLC attempt state as the shared attempt status."]
fn attempt_status(status: i32) -> Result<NativeAttemptStatus, NormalizeError> {
    match HtlcStatus::try_from(status) {
        Ok(HtlcStatus::InFlight) => Ok(NativeAttemptStatus::InFlight),
        Ok(HtlcStatus::Succeeded) => Ok(NativeAttemptStatus::Succeeded),
        Ok(HtlcStatus::Failed) => Ok(NativeAttemptStatus::Failed),
        _ => Err(invalid(PROTOCOL, DATASET, "unknown payment attempt status")),
    }
}

const fn attempt_entity_status(status: NativeAttemptStatus) -> EntityStatus {
    match status {
        NativeAttemptStatus::InFlight => EntityStatus::Pending,
        NativeAttemptStatus::Succeeded => EntityStatus::Complete,
        NativeAttemptStatus::Failed => EntityStatus::Failed,
    }
}
