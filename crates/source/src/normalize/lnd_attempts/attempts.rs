#![doc = r" LND HTLC attempt identity, lifecycle, and preimage rules."]

use super::super::{
    EntityStatus, Map, NormalizeError, PaymentAttemptFact, SourceLimits, Timestamp, Value,
    enforce_limit, parse_hash,
};
use super::route::{decode_lnd_payment_route, route_hop_count};
use super::values::{
    invalid_record, invalid_record_caused, native_u64, optional_nanos, required_positive_nanos,
};
use crate::Cause;
use std::collections::BTreeMap;

#[doc = r" Counts non-failed payment attempts and their cumulative route hops against"]
#[doc = r" `SourceLimits::max_edges`. Failed retries have no accounting effect and are"]
#[doc = r" already bounded by `SourceLimits::max_payload_bytes`."]
#[derive(Default)]
pub(in crate::normalize) struct ActiveAttemptCounts {
    attempts: usize,
    hops: usize,
}

impl ActiveAttemptCounts {
    pub(in crate::normalize) fn record(
        &mut self,
        status: NativeAttemptStatus,
        route_hops: usize,
        limits: SourceLimits,
    ) -> Result<(), NormalizeError> {
        if status == NativeAttemptStatus::Failed {
            return Ok(());
        }
        let max_edges = u64::try_from(limits.max_edges).unwrap_or(u64::MAX);
        self.attempts = self
            .attempts
            .checked_add(1)
            .ok_or_else(|| invalid_record("payment attempt count overflow"))?;
        enforce_limit("nested records", self.attempts, max_edges)?;
        self.hops = self
            .hops
            .checked_add(route_hops)
            .ok_or_else(|| invalid_record("payment route hop count overflow"))?;
        enforce_limit("payment route hops", self.hops, max_edges)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::normalize) enum NativeAttemptStatus {
    InFlight,
    Succeeded,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::normalize) enum NativeAttemptProfile {
    Ordinary,
    Amp,
    Blinded,
}

pub(in crate::normalize) struct DecodedAttempt {
    pub(in crate::normalize) fact: PaymentAttemptFact,
    pub(in crate::normalize) native_status: NativeAttemptStatus,
    pub(in crate::normalize) profile: NativeAttemptProfile,
    pub(in crate::normalize) amp_set_id: Option<[u8; 32]>,
    pub(in crate::normalize) unsupported_custom_channel: bool,
}

pub(in crate::normalize) fn decode_lnd_payment_attempts(
    object: &Map<String, Value>,
    limits: SourceLimits,
) -> Result<Vec<DecodedAttempt>, NormalizeError> {
    let Some(values) = object.get("htlcs") else {
        return Ok(Vec::new());
    };
    let values = values
        .as_array()
        .ok_or_else(|| invalid_record("htlcs must be an array"))?;
    let mut active_counts = ActiveAttemptCounts::default();
    let mut by_id = BTreeMap::new();
    for value in values {
        let htlc = value
            .as_object()
            .ok_or_else(|| invalid_record("payment htlc must be an object"))?;
        let attempt_id = native_u64(htlc, "attempt_id")?;
        if by_id.contains_key(&attempt_id) {
            return Err(invalid_record("duplicate payment attempt_id"));
        }
        let route = htlc
            .get("route")
            .and_then(Value::as_object)
            .ok_or_else(|| invalid_record("payment htlc route must be an object"))?;
        let native_status = attempt_status(htlc)?;
        active_counts.record(native_status, route_hop_count(route)?, limits)?;
        let attempt = decode_attempt(htlc, route, attempt_id, native_status)?;
        by_id.insert(attempt_id, attempt);
    }
    Ok(by_id.into_values().collect())
}

fn decode_attempt(
    htlc: &Map<String, Value>,
    route: &Map<String, Value>,
    attempt_id: u64,
    native_status: NativeAttemptStatus,
) -> Result<DecodedAttempt, NormalizeError> {
    let decoded_route = decode_lnd_payment_route(route)?;
    let started_at = required_positive_nanos(htlc, "attempt_time_ns")?;
    let resolved_at = resolved_time(htlc, native_status, started_at)?;
    let final_evidence = decoded_route.final_evidence;
    let preimage = validate_attempt_preimage(htlc, native_status)?;
    Ok(DecodedAttempt {
        fact: PaymentAttemptFact {
            attempt_id,
            principal: decoded_route.principal,
            fee: decoded_route.fee,
            gross: decoded_route.gross,
            started_at,
            resolved_at,
            status: entity_status(native_status),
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

fn attempt_status(htlc: &Map<String, Value>) -> Result<NativeAttemptStatus, NormalizeError> {
    match htlc.get("status").and_then(Value::as_str) {
        Some("IN_FLIGHT") => Ok(NativeAttemptStatus::InFlight),
        Some("SUCCEEDED") => Ok(NativeAttemptStatus::Succeeded),
        Some("FAILED") => Ok(NativeAttemptStatus::Failed),
        _ => Err(invalid_record("unknown payment attempt status")),
    }
}

const fn entity_status(status: NativeAttemptStatus) -> EntityStatus {
    match status {
        NativeAttemptStatus::InFlight => EntityStatus::Pending,
        NativeAttemptStatus::Succeeded => EntityStatus::Complete,
        NativeAttemptStatus::Failed => EntityStatus::Failed,
    }
}

fn resolved_time(
    htlc: &Map<String, Value>,
    status: NativeAttemptStatus,
    started_at: Timestamp,
) -> Result<Option<Timestamp>, NormalizeError> {
    let resolved = optional_nanos(htlc, "resolve_time_ns")?;
    resolved_time_core(resolved, status, started_at)
}

#[doc = r" Pure attempt resolution-time validation shared by the REST JSON and gRPC"]
#[doc = r" protobuf decoders. LND records wall-clock timestamps, so a terminal attempt's"]
#[doc = r" resolve time is clamped up to `started_at` when clock skew reverses their order."]
pub(in crate::normalize) fn resolved_time_core(
    resolved: Option<Timestamp>,
    status: NativeAttemptStatus,
    started_at: Timestamp,
) -> Result<Option<Timestamp>, NormalizeError> {
    match status {
        NativeAttemptStatus::InFlight if resolved.is_some() => {
            Err(invalid_record("in-flight attempt has resolve time"))
        }
        NativeAttemptStatus::InFlight => Ok(None),
        NativeAttemptStatus::Succeeded | NativeAttemptStatus::Failed => {
            let resolved =
                resolved.ok_or_else(|| invalid_record("terminal attempt lacks resolve time"))?;
            Ok(Some(resolved.max(started_at)))
        }
    }
}

pub(in crate::normalize) fn validate_attempt_preimage(
    htlc: &Map<String, Value>,
    status: NativeAttemptStatus,
) -> Result<Option<[u8; 32]>, NormalizeError> {
    let encoded = match htlc.get("preimage") {
        None | Some(Value::Null) => "",
        Some(Value::String(value)) => value,
        Some(_) => return Err(invalid_record("invalid attempt preimage encoding")),
    };
    if encoded.is_empty() {
        return validate_attempt_preimage_bytes(None, status);
    }
    let bytes = parse_hash(encoded).map_err(|cause| {
        let detail = if status == NativeAttemptStatus::Succeeded {
            "successful attempt lacks 32-byte preimage"
        } else {
            "non-successful attempt has preimage"
        };
        invalid_record_caused(detail, cause)
    })?;
    validate_attempt_preimage_bytes(Some(&bytes), status)
}

#[doc = r" Pure attempt preimage validation shared by the REST JSON and gRPC"]
#[doc = r" protobuf decoders. `None` means the attempt exposes no preimage; a"]
#[doc = r" successful attempt needs an exact 32-byte preimage, taken as reported."]
pub(in crate::normalize) fn validate_attempt_preimage_bytes(
    preimage: Option<&[u8]>,
    status: NativeAttemptStatus,
) -> Result<Option<[u8; 32]>, NormalizeError> {
    if status != NativeAttemptStatus::Succeeded {
        if preimage.is_some() {
            return Err(invalid_record("non-successful attempt has preimage"));
        }
        return Ok(None);
    }
    let preimage: [u8; 32] = preimage
        .ok_or_else(|| invalid_record("successful attempt lacks 32-byte preimage"))?
        .try_into()
        .map_err(|error| {
            invalid_record_caused(
                "successful attempt lacks 32-byte preimage",
                Cause::from(error),
            )
        })?;
    Ok(Some(preimage))
}
