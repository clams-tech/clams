#![doc = r" Exact protobuf decoding of one LND gRPC `ForwardingEvent` row."]

use super::super::{
    Amount, DecodedFact, DecodedRecord, EntityStatus, ExactAmount, ForwardFact, NormalizeError,
    SourceLimits, SourceOrdering, SourceRecordId, enforce_limit, invalid, invalid_caused,
    timestamp_from_nanos, validate_decoder_version,
};
use super::identity::scan_forward_row;
use super::{DATASET, PROTOCOL};
use crate::Cause;
use lnd_rs::proto::lnrpc::ForwardingEvent;
use prost::Message;

#[doc = r" Nanoseconds in one whole second, for deprecated field crosschecks."]
const NS_PER_SECOND: u64 = 1_000_000_000;
#[doc = r" Millisatoshis in one whole satoshi, for deprecated field crosschecks."]
const MSAT_PER_SAT: u64 = 1_000;

#[doc = r" Decodes one retained LND gRPC `ForwardingEvent` row under one explicit"]
#[doc = r" offline decoder contract."]
#[doc = r""]
#[doc = r" The bytes are exact `lnrpc.ForwardingEvent` protobuf message bytes. The"]
#[doc = r" gRPC transport binding — source version, dataset, payload encoding, and"]
#[doc = r" normalization profile — is enforced by the caller on the retained"]
#[doc = r" envelope; this decoder owns the wire contract and the shared LND forward"]
#[doc = r" semantics."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`NormalizeError`] when the decoder version is unsupported, the"]
#[doc = r" bound is exceeded, or the row is structurally or semantically invalid."]
pub fn decode_lnd_grpc_forward_record(
    bytes: &[u8],
    decoder_version: u32,
    limits: SourceLimits,
) -> Result<DecodedRecord, NormalizeError> {
    validate_decoder_version(decoder_version)?;
    enforce_limit("payload", bytes.len(), limits.max_payload_bytes)?;
    decode_row(bytes)
}

#[doc = r" Decodes one LND gRPC `ForwardingEvent` row using the shared LND forward"]
#[doc = r" semantics."]
#[doc = r""]
#[doc = r" The native `timestamp_ns` is the stable identity and the settlement"]
#[doc = r" time. Channel and amount anchors must be positive; the fee may be zero."]
#[doc = r" The fee equation `amt_in_msat - amt_out_msat == fee_msat` is required,"]
#[doc = r" and any present deprecated second or satoshis field must agree with the"]
#[doc = r" native evidence, matching the REST forward contract."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`NormalizeError`] for malformed wire data, missing identity,"]
#[doc = r" invalid anchors, a fee mismatch, or contradictory deprecated evidence."]
pub(super) fn decode_row(bytes: &[u8]) -> Result<DecodedRecord, NormalizeError> {
    let identity = scan_forward_row(bytes)?;
    let timestamp_ns = identity.timestamp_ns;
    if timestamp_ns == 0 || timestamp_ns > i64::MAX.cast_unsigned() {
        return Err(invalid(
            PROTOCOL,
            DATASET,
            "timestamp_ns must be a positive signed Unix nanosecond",
        ));
    }
    let event = ForwardingEvent::decode(bytes).map_err(|error| {
        invalid_caused(
            PROTOCOL,
            DATASET,
            "invalid LND forward protobuf wire",
            Cause::from(error),
        )
    })?;
    let deprecated_timestamp = identity.deprecated_timestamp.map_err(|error| {
        invalid_caused(
            PROTOCOL,
            DATASET,
            "invalid LND forward protobuf wire",
            Cause::from(error),
        )
    })?;
    if event.chan_id_in == 0 {
        return Err(invalid(PROTOCOL, DATASET, "chan_id_in must be positive"));
    }
    if event.chan_id_out == 0 {
        return Err(invalid(PROTOCOL, DATASET, "chan_id_out must be positive"));
    }
    let amt_in_msat = event.amt_in_msat;
    let amt_out_msat = event.amt_out_msat;
    if amt_in_msat == 0 {
        return Err(invalid(
            PROTOCOL,
            DATASET,
            "invalid native forwarding amount amt_in_msat",
        ));
    }
    if amt_out_msat == 0 {
        return Err(invalid(
            PROTOCOL,
            DATASET,
            "invalid native forwarding amount amt_out_msat",
        ));
    }
    let fee_msat = event.fee_msat;
    validate_deprecated_fields(
        &event,
        deprecated_timestamp,
        timestamp_ns,
        amt_in_msat,
        amt_out_msat,
        fee_msat,
    )?;
    let resolved_at = timestamp_from_nanos(timestamp_ns)?;
    Ok(DecodedRecord {
        source_id: SourceRecordId::new(&format!("lnd-forward-timestamp-ns:{timestamp_ns}"))?,
        source_order: Some(SourceOrdering::Monotonic(timestamp_ns)),
        source_event_time: Some(resolved_at),
        fact: DecodedFact::Forward(ForwardFact {
            incoming_channel: event.chan_id_in.to_string(),
            outgoing_channel: event.chan_id_out.to_string(),

            incoming_htlc_id: None,
            outgoing_htlc_id: None,
            amount_in: ExactAmount::new(Amount::from_msats(amt_in_msat)),
            amount_out: ExactAmount::new(Amount::from_msats(amt_out_msat)),
            fee: ExactAmount::new(Amount::from_msats(fee_msat)),
            received_at: None,
            resolved_at: Some(resolved_at),
            status: EntityStatus::Complete,
        }),
    })
}

#[doc = r" Crosschecks any present deprecated whole-second or whole-satoshi field"]
#[doc = r" against the native nanosecond and millisatoshi evidence, mirroring the"]
#[doc = r" REST forward contract."]
fn validate_deprecated_fields(
    event: &ForwardingEvent,
    deprecated_timestamp: u64,
    timestamp_ns: u64,
    amt_in_msat: u64,
    amt_out_msat: u64,
    fee_msat: u64,
) -> Result<(), NormalizeError> {
    for (field, actual, expected) in [
        (
            "timestamp",
            deprecated_timestamp,
            timestamp_ns / NS_PER_SECOND,
        ),
        ("amt_in", event.amt_in, amt_in_msat / MSAT_PER_SAT),
        ("amt_out", event.amt_out, amt_out_msat / MSAT_PER_SAT),
        ("fee", event.fee, fee_msat / MSAT_PER_SAT),
    ] {
        if actual != 0 && actual != expected {
            return Err(invalid(
                PROTOCOL,
                DATASET,
                &format!("deprecated {field} contradicts millisatoshi evidence"),
            ));
        }
    }
    Ok(())
}
