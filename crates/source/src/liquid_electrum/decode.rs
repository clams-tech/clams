#![doc = "Decoding of Liquid Electrum frames and responses."]
use super::{DecodeError, DecodedResponse, FrameKind, HistoryEntry, Limits, Request, Response};
use crate::Cause;
use crate::{
    electrum::rpc,
    liquid_consensus::{self, ConsensusError},
};
use elements::BlockHeader;
use serde_json::{Map, Value};

mod history;

#[doc = r" Classify one bounded strict JSON-RPC frame without interpreting its result."]
#[doc = r""]
#[doc = r" A matching numeric response id is retained as a response even when the"]
#[doc = r" server supplied an error or malformed result. Only the two existing"]
#[doc = r" subscription methods can classify as notifications."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error for an oversized or invalid JSON object, or when the frame"]
#[doc = r" is neither a response with the expected id nor a recognized notification."]
pub fn classify_frame(
    bytes: &[u8],
    expected_id: u64,
    max_payload_bytes: usize,
) -> Result<FrameKind, DecodeError> {
    let object = rpc::parse_envelope(bytes, max_payload_bytes)?;
    classify_object(&object, expected_id)
}

#[doc = r" Decode one retained successful native JSON-RPC body for its request."]
#[doc = r""]
#[doc = r" This validates bounded syntax, response correlation, and the response's"]
#[doc = r" native fields. It does not establish server authentication, wallet"]
#[doc = r" ownership, active-chain status, merkle inclusion, federation state, or"]
#[doc = r" complete history."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a typed error for an oversized or malformed frame, mismatched"]
#[doc = r" response/request identity, invalid native fields or consensus bytes, a"]
#[doc = r" caller limit violation, or a non-null JSON-RPC error."]
pub fn decode_response(
    request: &Request,
    expected_id: u64,
    bytes: &[u8],
    limits: Limits,
) -> Result<DecodedResponse, DecodeError> {
    let object = rpc::parse_envelope(bytes, limits.max_payload_bytes)?;
    match classify_object(&object, expected_id)? {
        FrameKind::Response => {}
        FrameKind::Notification => return Err(DecodeError::UnexpectedNotification),
    }
    if object.get("error").is_some_and(|error| !error.is_null()) {
        return Err(DecodeError::RpcError);
    }
    let result = rpc::take_result(object)?;
    let response = match request {
        Request::HeadersSubscribe => decode_tip(&result, limits.max_header_bytes)?,
        Request::BlockHeader { .. } => {
            Response::BlockHeader(Box::new(decode_header(&result, limits.max_header_bytes)?))
        }
        Request::ScriptHistory { .. } => {
            Response::ScriptHistory(history::decode(&result, limits.max_history_entries)?)
        }
        Request::Transaction { .. } => {
            let text = result
                .as_str()
                .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
            let transaction =
                liquid_consensus::transaction_hex(text.as_bytes(), limits.max_transaction_bytes)
                    .map_err(|error| {
                        map_consensus_error(error, DecodeError::TransactionTooLarge)
                    })?;
            Response::Transaction(transaction)
        }
    };
    Ok(DecodedResponse { response })
}

fn classify_object(
    object: &Map<String, Value>,
    expected_id: u64,
) -> Result<FrameKind, DecodeError> {
    if let Some(id) = object.get("id") {
        if let Some(actual_id) = id.as_u64() {
            return if actual_id == expected_id {
                Ok(FrameKind::Response)
            } else {
                Err(DecodeError::ResponseIdMismatch)
            };
        }
        if !id.is_null() {
            return Err(DecodeError::ResponseIdMismatch);
        }
    }
    let notification = object
        .get("method")
        .and_then(Value::as_str)
        .and_then(rpc::Method::from_name)
        .is_some_and(rpc::Method::is_subscription)
        && object.get("params").is_some_and(Value::is_array)
        && !object.contains_key("result")
        && !object.contains_key("error");
    if notification {
        Ok(FrameKind::Notification)
    } else {
        Err(DecodeError::ResponseIdMismatch)
    }
}

fn decode_tip(value: &Value, max_header_bytes: usize) -> Result<Response, DecodeError> {
    let height =
        crate::native_json::u32_value(value.get("height")).map_err(DecodeError::InvalidField)?;
    let header = decode_header(
        value
            .get("hex")
            .ok_or(DecodeError::InvalidField(Cause::Rejected))?,
        max_header_bytes,
    )?;
    Ok(Response::Tip {
        height,
        header: Box::new(header),
    })
}

fn decode_header(value: &Value, max_header_bytes: usize) -> Result<BlockHeader, DecodeError> {
    let text = value
        .as_str()
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    liquid_consensus::header_hex(text.as_bytes(), max_header_bytes)
        .map_err(|error| map_consensus_error(error, DecodeError::HeaderTooLarge))
}

fn map_consensus_error(error: ConsensusError, too_large: DecodeError) -> DecodeError {
    match error {
        ConsensusError::TooLarge => too_large,
        ConsensusError::InvalidConsensus(cause) => DecodeError::InvalidConsensus(cause),
    }
}
