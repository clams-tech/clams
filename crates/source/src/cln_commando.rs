#![doc = " Bounded offline decoding of raw Core Lightning Commando JSON-RPC envelopes."]
#![doc = ""]
#![doc = " The exact envelope remains the retained evidence. Only the checked `result`"]
#![doc = " value is passed to the existing CLN source decoder."]

use crate::Cause;
use crate::cln_rest;
use bitcoin::hashes::{Hash as _, HashEngine as _, sha256};
use serde::Deserialize;
use serde_json::value::RawValue;

#[doc = " Safe envelope failures; raw provider content is never included in errors."]
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum DecodeError {
    #[doc = " The exact Commando response exceeds its retained byte bound."]
    #[error("Core Lightning Commando response exceeds byte limit")]
    PayloadTooLarge,
    #[doc = " The response is not a valid JSON-RPC 2.0 envelope for this request."]
    #[error("invalid Core Lightning Commando response envelope: {0}")]
    InvalidEnvelope(Cause),
    #[doc = " The result object failed CLN source decoding."]
    #[error("invalid Core Lightning Commando result")]
    InvalidResult,
}

#[doc = " Derives the stable Commando JSON-RPC ID from one persisted work key."]
#[doc = ""]
#[doc = " The domain separator keeps this identity distinct from unrelated hashes."]
#[doc = " Recomputing it after restart gives the same ID for the same immutable work."]
#[must_use]
pub fn request_id(work_key: &str) -> u64 {
    let mut engine = sha256::Hash::engine();
    engine.input(b"clams:cln-commando-request-id:v1:");
    engine.input(work_key.as_bytes());
    let digest = sha256::Hash::from_engine(engine).to_byte_array();
    let mut id_bytes = [0; 8];
    id_bytes.copy_from_slice(&digest[..8]);
    let id = u64::from_be_bytes(id_bytes);
    if id == 0 { 1 } else { id }
}

#[derive(Deserialize)]
struct Envelope<'a> {
    #[serde(borrow)]
    jsonrpc: &'a str,
    id: u64,
    #[serde(borrow)]
    result: &'a RawValue,
}

#[doc = " Checks the request ID and JSON-RPC shape, then decodes only its raw result."]
#[doc = ""]
#[doc = " Record slices borrow the original result."]
#[doc = " The caller still retains the exact complete envelope bytes."]
#[doc = ""]
#[doc = " # Errors"]
#[doc = " Rejects over-limit or malformed envelopes and invalid CLN results."]
pub fn decode_response<'a>(
    request: &cln_rest::Request,
    request_id: u64,
    bytes: &'a [u8],
    max_payload_bytes: usize,
) -> Result<cln_rest::DecodedResponse<'a>, DecodeError> {
    if bytes.len() > max_payload_bytes {
        return Err(DecodeError::PayloadTooLarge);
    }
    let limits = cln_rest::Limits::new(max_payload_bytes).or(Err(DecodeError::PayloadTooLarge))?;
    let object = crate::native_json::object(bytes).map_err(DecodeError::InvalidEnvelope)?;
    let envelope = serde_json::from_slice::<Envelope<'a>>(bytes)
        .or(Err(DecodeError::InvalidEnvelope(Cause::Rejected)))?;
    if envelope.jsonrpc != "2.0"
        || envelope.id != request_id
        || object.contains_key("error")
        || !object.contains_key("result")
    {
        return Err(DecodeError::InvalidEnvelope(Cause::Rejected));
    }
    cln_rest::decode_response(request, 200, envelope.result.get().as_bytes(), limits)
        .or(Err(DecodeError::InvalidResult))
}
