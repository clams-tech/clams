#![doc = "Decoding of NWC responses."]
use super::{
    Bolt11Details, Candidate, DecodeError, DecodedResponse, Direction, GetInfo, LegacyBolt11Record,
    Limits, ListTransactionsRequest, LookupSelector, MAX_CAPABILITIES, Millisatoshi, Network,
    PaymentDetails, PaymentHash, PaymentRecord, PaymentState, PaymentType, Preimage, Request,
    Response, ServiceError, TransactionId, TransactionPage, UnixSeconds,
};
use crate::Cause;
use crate::native_json;
use serde_json::{Map, Value};
use std::collections::BTreeSet;

mod fields;
use fields::{
    as_object, as_object_non_null, bounded_name, msat, non_null, nonempty_text, optional,
    optional_nullable, required, required_name, required_text, required_u64, seconds, text,
    unsigned,
};

const MAX_ERROR_MESSAGE_BYTES: usize = 1024;
const MAX_FAILURE_REASON_BYTES: usize = 1024;
const MAX_INVOICE_BYTES: usize = 16 * 1024;
const MAX_DESCRIPTION_BYTES: usize = 4096;
const MAX_DESCRIPTION_HASH_BYTES: usize = 256;

#[doc = r" Decodes one exact decrypted NWC response plaintext without authenticating it."]
#[doc = r""]
#[doc = r" The caller must first retain and validate the surrounding Nostr event and"]
#[doc = r" outstanding-request provenance. A successful parse establishes only JSON"]
#[doc = r" and pinned NWC field semantics; it does not prove author, cipher, wallet,"]
#[doc = r" account ownership, history completeness, or economic journal eligibility."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects byte/count/depth/duplicate limits, method mismatches, invalid"]
#[doc = r" success/error envelopes, malformed fields, and lookup identity"]
#[doc = r" mismatches. No partial page is returned."]
pub fn decode_response(
    request: &Request,
    bytes: &[u8],
    limits: Limits,
) -> Result<DecodedResponse, DecodeError> {
    if bytes.len() > limits.max_payload_bytes {
        return Err(DecodeError::PayloadTooLarge);
    }
    let object = native_json::object(bytes).map_err(DecodeError::InvalidJson)?;
    if required_name(&object, "result_type")? != request.method() {
        return Err(DecodeError::MethodMismatch);
    }
    let result = non_null(&object, "result");
    let error = non_null(&object, "error");
    let response = match (result, error) {
        (Some(result), None) => decode_success(request, as_object(result)?)?,
        (None, Some(error)) => method_error(request, service_error(as_object(error)?)?),
        _ => return Err(DecodeError::InvalidEnvelope),
    };
    Ok(DecodedResponse::new(response))
}

#[doc = r" Decodes one stored list row, such as a record kept from an earlier list response."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects malformed JSON or a row outside the pinned NWC record profile."]
pub(crate) fn decode_stored_candidate(bytes: &[u8]) -> Result<Candidate, DecodeError> {
    let object = native_json::object(bytes).map_err(DecodeError::InvalidJson)?;
    candidate(&object)
}

fn decode_success(request: &Request, result: &Map<String, Value>) -> Result<Response, DecodeError> {
    match request {
        Request::GetInfo => Ok(Response::GetInfo(Ok(get_info(result)?))),
        Request::GetBalance => Ok(Response::GetBalance(Ok(Millisatoshi::new(required_u64(
            result, "balance",
        )?)))),
        Request::ListTransactions(page) => Ok(Response::ListTransactions(Ok(transaction_page(
            result, *page,
        )?))),
        Request::LookupPayment(selector) => {
            let record = payment_record(result)?;
            validate_lookup_identity(selector, &record)?;
            Ok(Response::LookupPayment(Ok(Box::new(record))))
        }
    }
}

const fn method_error(request: &Request, error: ServiceError) -> Response {
    match request {
        Request::GetInfo => Response::GetInfo(Err(error)),
        Request::GetBalance => Response::GetBalance(Err(error)),
        Request::ListTransactions(_) => Response::ListTransactions(Err(error)),
        Request::LookupPayment(_) => Response::LookupPayment(Err(error)),
    }
}

fn service_error(value: &Map<String, Value>) -> Result<ServiceError, DecodeError> {
    let code = required_name(value, "code")?.to_owned();
    let message = required_text(value, "message", MAX_ERROR_MESSAGE_BYTES)?.to_owned();
    Ok(ServiceError::new(code, message))
}

fn get_info(value: &Map<String, Value>) -> Result<GetInfo, DecodeError> {
    let network = match required_name(value, "network")? {
        "mainnet" => Network::Mainnet,
        "testnet" => Network::Testnet,
        "signet" => Network::Signet,
        "regtest" => Network::Regtest,
        other => Network::Unsupported(other.to_owned()),
    };
    let methods = string_list(required(value, "methods")?)?;
    let extensions = optional(value, "extensions", string_list)?;
    Ok(GetInfo {
        network,
        methods,
        extensions,
    })
}

fn string_list(value: &Value) -> Result<Vec<String>, DecodeError> {
    let values = value.as_array().ok_or(DecodeError::InvalidField)?;
    if values.len() > MAX_CAPABILITIES {
        return Err(DecodeError::TooManyCapabilities);
    }
    let mut seen = BTreeSet::new();
    values
        .iter()
        .map(|value| {
            let name = bounded_name(value.as_str().ok_or(DecodeError::InvalidField)?)?;
            if !seen.insert(name) {
                return Err(DecodeError::InvalidField);
            }
            Ok(name.to_owned())
        })
        .collect()
}

fn transaction_page(
    value: &Map<String, Value>,
    request: ListTransactionsRequest,
) -> Result<TransactionPage, DecodeError> {
    let values = required(value, "transactions")?
        .as_array()
        .ok_or(DecodeError::InvalidField)?;
    if values.len() > usize::from(request.limit()) {
        return Err(DecodeError::PageTooLarge);
    }
    let mut transactions = Vec::with_capacity(values.len());
    for value in values {
        let object = as_object(value)?;
        let candidate = candidate(object)?;
        let created_at = candidate.created_at();
        if created_at.value() > request.until() {
            return Err(DecodeError::InvalidRange);
        }
        transactions.push(candidate);
    }
    let count = u64::try_from(transactions.len())
        .map_err(|error| DecodeError::CursorExhausted(Cause::from(error)))?;
    let next_offset = request
        .offset()
        .checked_add(count)
        .ok_or(DecodeError::CursorExhausted(Cause::Rejected))?;
    Ok(TransactionPage {
        transactions,
        total_count: optional(value, "total_count", unsigned)?,
        next_offset,
    })
}

fn candidate(value: &Map<String, Value>) -> Result<Candidate, DecodeError> {
    if value.contains_key("transaction_id") {
        return payment_record(value).map(Candidate::Common);
    }
    if value.contains_key("payment_type") || value.contains_key("details") {
        return Err(DecodeError::InvalidIdentity(Cause::Rejected));
    }
    legacy_record(value).map(Candidate::LegacyBolt11)
}

fn payment_record(value: &Map<String, Value>) -> Result<PaymentRecord, DecodeError> {
    let transaction_id = TransactionId::new(required_text(value, "transaction_id", 256)?)
        .map_err(|error| DecodeError::InvalidIdentity(Cause::from(error)))?;
    let direction = direction(required_name(value, "type")?);
    let state = state(required_name(value, "state")?);
    let payment_type = payment_type(required_name(value, "payment_type")?);
    let failure_reason = failure_reason(value, &state)?;
    if let Some(metadata) = value.get("metadata") {
        as_object_non_null(metadata)?;
    }
    let details = payment_details(value, &payment_type)?;
    Ok(PaymentRecord {
        transaction_id,
        direction,
        state,
        payment_type,
        amount: Millisatoshi::new(required_u64(value, "amount")?),
        fees_paid: optional(value, "fees_paid", msat)?,
        created_at: UnixSeconds::new(required_u64(value, "created_at")?),
        updated_at: optional(value, "updated_at", seconds)?,
        expires_at: optional(value, "expires_at", seconds)?,
        settled_at: optional(value, "settled_at", seconds)?,
        failure_reason,
        details,
    })
}

#[doc = r" Decodes the bounded failure reason, which a failed payment must carry."]
fn failure_reason(
    value: &Map<String, Value>,
    state: &PaymentState,
) -> Result<Option<String>, DecodeError> {
    let failure_reason = optional(value, "failure_reason", |value| {
        text(value, MAX_FAILURE_REASON_BYTES).map(str::to_owned)
    })?;
    if matches!(state, PaymentState::Failed) && failure_reason.is_none() {
        return Err(DecodeError::InvalidField);
    }
    Ok(failure_reason)
}

fn payment_details(
    value: &Map<String, Value>,
    payment_type: &PaymentType,
) -> Result<PaymentDetails, DecodeError> {
    let details_object = as_object(required(value, "details")?)?;
    Ok(match payment_type {
        PaymentType::Bolt11 => PaymentDetails::Bolt11(bolt11_details(details_object)?),
        PaymentType::Unsupported(_) => PaymentDetails::Unsupported,
    })
}

fn legacy_record(value: &Map<String, Value>) -> Result<LegacyBolt11Record, DecodeError> {
    let payment_hash = payment_hash(required_text(value, "payment_hash", 64)?)?;
    let preimage = match value.get("preimage") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let value = text(value, 64)?;
            (!value.is_empty()).then(|| preimage(value)).transpose()?
        }
    };
    if let Some(metadata) = non_null(value, "metadata") {
        as_object_non_null(metadata)?;
    }
    Ok(LegacyBolt11Record {
        direction: direction(required_name(value, "type")?),
        state: optional_nullable(value, "state", |value| {
            Ok(state(bounded_name(
                value.as_str().ok_or(DecodeError::InvalidField)?,
            )?))
        })?,
        payment_hash,
        preimage,
        amount: Millisatoshi::new(required_u64(value, "amount")?),
        fees_paid: optional_nullable(value, "fees_paid", msat)?,
        created_at: UnixSeconds::new(required_u64(value, "created_at")?),
        expires_at: optional_nullable(value, "expires_at", seconds)?,
        settled_at: optional_nullable(value, "settled_at", seconds)?,
    })
}

fn bolt11_details(value: &Map<String, Value>) -> Result<Bolt11Details, DecodeError> {
    let payment_hash = payment_hash(required_text(value, "payment_hash", 64)?)?;
    Ok(Bolt11Details {
        payment_hash,
        invoice: optional(value, "invoice", |value| {
            nonempty_text(value, MAX_INVOICE_BYTES).map(str::to_owned)
        })?,
        preimage: optional(value, "preimage", |value| preimage(text(value, 64)?))?,
        description: optional(value, "description", |value| {
            text(value, MAX_DESCRIPTION_BYTES).map(str::to_owned)
        })?,
        description_hash: optional(value, "description_hash", |value| {
            nonempty_text(value, MAX_DESCRIPTION_HASH_BYTES).map(str::to_owned)
        })?,
    })
}

fn validate_lookup_identity(
    selector: &LookupSelector,
    record: &PaymentRecord,
) -> Result<(), DecodeError> {
    match selector {
        LookupSelector::TransactionId(expected) if &record.transaction_id == expected => Ok(()),
        LookupSelector::Bolt11PaymentHash(expected) => match &record.details {
            PaymentDetails::Bolt11(details) if details.payment_hash == *expected => Ok(()),
            PaymentDetails::Bolt11(_) | PaymentDetails::Unsupported => {
                Err(DecodeError::IdentityMismatch)
            }
        },
        LookupSelector::TransactionId(_) => Err(DecodeError::IdentityMismatch),
    }
}

fn payment_hash(value: &str) -> Result<PaymentHash, DecodeError> {
    PaymentHash::parse(value).ok_or(DecodeError::InvalidIdentity(Cause::Rejected))
}

fn preimage(value: &str) -> Result<Preimage, DecodeError> {
    Preimage::parse(value).ok_or(DecodeError::InvalidIdentity(Cause::Rejected))
}

fn direction(value: &str) -> Direction {
    match value {
        "incoming" => Direction::Incoming,
        "outgoing" => Direction::Outgoing,
        other => Direction::Unsupported(other.to_owned()),
    }
}

fn state(value: &str) -> PaymentState {
    match value {
        "pending" => PaymentState::Pending,
        "accepted" => PaymentState::Accepted,
        "settled" => PaymentState::Settled,
        "failed" => PaymentState::Failed,
        "expired" => PaymentState::Expired,
        "canceled" => PaymentState::Canceled,
        other => PaymentState::Unsupported(other.to_owned()),
    }
}

fn payment_type(value: &str) -> PaymentType {
    match value {
        "bolt11" => PaymentType::Bolt11,
        other => PaymentType::Unsupported(other.to_owned()),
    }
}
