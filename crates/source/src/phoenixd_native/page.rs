#![doc = "Decoding of phoenixd native payment pages."]
use crate::Cause;
use crate::raw_records::{BoundedRecords, from_exact};
use std::collections::BTreeSet;

use serde_json::{Map, Value, value::RawValue};

use crate::native_json;

use super::{
    ByteRange, DecodeError, MAX_INVOICE_BYTES, MAX_NATIVE_TEXT_BYTES, NativeHash32,
    PaymentIdentity, PaymentPage, PaymentPageRequest, PaymentReviewReason, PaymentRow,
    ReviewRecord,
};

type IdentityParser = fn(&str) -> Result<PaymentIdentity, PaymentReviewReason>;

#[derive(Clone, Copy)]
pub(super) enum Direction {
    Incoming,
    Outgoing,
}

pub(super) fn decode(
    bytes: &[u8],
    request: PaymentPageRequest,
    record_limit: u16,
    direction: Direction,
) -> Result<PaymentPage<'_>, DecodeError> {
    if request.limit() > record_limit {
        return Err(DecodeError::PageTooLarge);
    }
    let raw = from_exact(
        bytes,
        BoundedRecords {
            limit: usize::from(request.limit()),
            expecting: "a bounded Phoenixd payment array",
        },
    )
    .map_err(DecodeError::InvalidJson)?;
    if raw.too_large {
        return Err(DecodeError::PageTooLarge);
    }
    let fills_limit = raw.records.len() == usize::from(request.limit());
    let mut seen = BTreeSet::new();
    let records = raw
        .records
        .into_iter()
        .map(|raw| review_record(bytes, raw, direction, &mut seen))
        .collect::<Result<_, _>>()?;
    Ok(PaymentPage {
        records,
        fills_limit,
    })
}

fn review_record<'a>(
    body: &'a [u8],
    raw: &'a RawValue,
    direction: Direction,
    seen: &mut BTreeSet<PaymentIdentity>,
) -> Result<ReviewRecord<'a>, DecodeError> {
    let original = raw.get().as_bytes();
    let start = original
        .as_ptr()
        .addr()
        .checked_sub(body.as_ptr().addr())
        .ok_or(DecodeError::InvalidJson(Cause::Rejected))?;
    let byte_range = ByteRange {
        start: u32::try_from(start)
            .map_err(|error| DecodeError::InvalidJson(Cause::from(error)))?,
        end: u32::try_from(
            start
                .checked_add(original.len())
                .ok_or(DecodeError::InvalidJson(Cause::Rejected))?,
        )
        .map_err(|error| DecodeError::InvalidJson(Cause::from(error)))?,
    };
    let Ok(object) = native_json::object(original) else {
        return Ok(ReviewRecord {
            original,
            byte_range,
            identity: None,
            reason: PaymentReviewReason::MalformedRecord,
            payment: None,
        });
    };
    let (identity, identity_reason) = identity(&object, direction);
    let reason = if let Some(identity) = identity
        && !seen.insert(identity)
    {
        PaymentReviewReason::DuplicateIdentity
    } else {
        identity_reason.unwrap_or_else(|| classify(&object, direction))
    };
    let payment = identity
        .filter(|_| reason == PaymentReviewReason::LossyAmount)
        .and_then(|identity| payment_row(&object, direction, identity));
    Ok(ReviewRecord {
        original,
        byte_range,
        identity,
        reason,
        payment,
    })
}

fn payment_row(
    object: &Map<String, Value>,
    direction: Direction,
    identity: PaymentIdentity,
) -> Option<PaymentRow> {
    let amount_key = match direction {
        Direction::Incoming => "receivedSat",
        Direction::Outgoing => "sent",
    };
    let hash = match (direction, identity) {
        (Direction::Incoming, PaymentIdentity::Incoming(hash)) => Some(hash),
        _ => match object.get("paymentHash") {
            Some(Value::String(value)) => hash32(value),
            _ => None,
        },
    };
    Some(PaymentRow {
        identity,
        subtype: object.get("subType")?.as_str()?.to_owned(),
        payment_hash: hash,
        is_paid: object.get("isPaid")?.as_bool()?,
        amount_sat: object
            .get(amount_key)
            .and_then(super::native_nonnegative_long)?,
        fees_msat: object
            .get("fees")
            .and_then(super::native_nonnegative_long)?,
        created_at: object
            .get("createdAt")
            .and_then(super::native_nonnegative_long)?,
        completed_at: object
            .get("completedAt")
            .and_then(super::native_nonnegative_long),
    })
}

fn identity(
    object: &Map<String, Value>,
    direction: Direction,
) -> (Option<PaymentIdentity>, Option<PaymentReviewReason>) {
    let (key, parse): (&str, IdentityParser) = match direction {
        Direction::Incoming => ("paymentHash", incoming_identity),
        Direction::Outgoing => ("paymentId", outgoing_identity),
    };
    match object.get(key) {
        None => (None, Some(PaymentReviewReason::MissingIdentity)),
        Some(Value::String(value)) => match parse(value) {
            Ok(identity) => (Some(identity), None),
            Err(reason) => (None, Some(reason)),
        },
        Some(_) => (None, Some(PaymentReviewReason::InvalidIdentity)),
    }
}

fn incoming_identity(value: &str) -> Result<PaymentIdentity, PaymentReviewReason> {
    hash32(value)
        .map(PaymentIdentity::Incoming)
        .ok_or(PaymentReviewReason::InvalidIdentity)
}

fn outgoing_identity(value: &str) -> Result<PaymentIdentity, PaymentReviewReason> {
    let Ok(uuid) = uuid::Uuid::parse_str(value) else {
        return Err(PaymentReviewReason::InvalidIdentity);
    };
    if uuid.to_string() != value {
        return Err(PaymentReviewReason::InvalidIdentity);
    }
    Ok(PaymentIdentity::Outgoing(uuid.into_bytes()))
}

fn classify(object: &Map<String, Value>, direction: Direction) -> PaymentReviewReason {
    let expected_type = match direction {
        Direction::Incoming => "incoming_payment",
        Direction::Outgoing => "outgoing_payment",
    };
    match object.get("type") {
        None => return PaymentReviewReason::MissingDiscriminator,
        Some(Value::String(value)) if value == expected_type => {}
        Some(Value::String(_)) => return PaymentReviewReason::UnsupportedDiscriminator,
        Some(_) => return PaymentReviewReason::MalformedRecord,
    }
    let subtype = match object.get("subType") {
        None => return PaymentReviewReason::MissingSubtype,
        Some(Value::String(value)) if value.len() <= MAX_NATIVE_TEXT_BYTES => value.as_str(),
        Some(_) => return PaymentReviewReason::MalformedRecord,
    };
    let supported = match direction {
        Direction::Incoming => subtype == "lightning",
        Direction::Outgoing => matches!(
            subtype,
            "lightning"
                | "auto_liquidity"
                | "manual_liquidity"
                | "splice_out"
                | "splice_cpfp"
                | "channel_close"
        ),
    };
    if !supported {
        return PaymentReviewReason::UnsupportedSubtype;
    }
    let valid = match direction {
        Direction::Incoming => valid_incoming(object),
        Direction::Outgoing => valid_outgoing(object),
    };
    if valid {
        PaymentReviewReason::LossyAmount
    } else {
        PaymentReviewReason::MalformedRecord
    }
}

fn valid_incoming(object: &Map<String, Value>) -> bool {
    hash_field(object, "preimage", false)
        && nullable_text(object, "externalId", MAX_NATIVE_TEXT_BYTES)
        && nullable_text(object, "description", MAX_NATIVE_TEXT_BYTES)
        && nullable_text(object, "invoice", MAX_INVOICE_BYTES)
        && boolean(object, "isPaid")
        && boolean(object, "isExpired")
        && nullable_unsigned(object, "requestedSat")
        && unsigned(object, "receivedSat")
        && unsigned(object, "fees")
        && nullable_text(object, "payerNote", MAX_NATIVE_TEXT_BYTES)
        && nullable_public_key(object, "payerKey")
        && nullable_unsigned(object, "expiresAt")
        && nullable_unsigned(object, "completedAt")
        && unsigned(object, "createdAt")
}

fn valid_outgoing(object: &Map<String, Value>) -> bool {
    hash_field(object, "paymentHash", true)
        && hash_field(object, "preimage", true)
        && hash_field(object, "txId", true)
        && boolean(object, "isPaid")
        && unsigned(object, "sent")
        && unsigned(object, "fees")
        && nullable_text(object, "invoice", MAX_INVOICE_BYTES)
        && nullable_unsigned(object, "completedAt")
        && unsigned(object, "createdAt")
}

fn boolean(object: &Map<String, Value>, key: &str) -> bool {
    object.get(key).is_some_and(Value::is_boolean)
}

fn unsigned(object: &Map<String, Value>, key: &str) -> bool {
    object
        .get(key)
        .and_then(super::native_nonnegative_long)
        .is_some()
}

fn nullable_unsigned(object: &Map<String, Value>, key: &str) -> bool {
    matches!(object.get(key), None | Some(Value::Null)) || unsigned(object, key)
}

fn nullable_text(object: &Map<String, Value>, key: &str, bound: usize) -> bool {
    match object.get(key) {
        None | Some(Value::Null) => true,
        Some(Value::String(value)) => value.len() <= bound,
        _ => false,
    }
}

fn nullable_public_key(object: &Map<String, Value>, key: &str) -> bool {
    match object.get(key) {
        None | Some(Value::Null) => true,
        Some(Value::String(value)) => {
            value.len() == 66
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        }
        _ => false,
    }
}

fn hash_field(object: &Map<String, Value>, key: &str, nullable: bool) -> bool {
    match object.get(key) {
        None | Some(Value::Null) => nullable,
        Some(Value::String(value)) => hash32(value).is_some(),
        _ => false,
    }
}

pub(super) fn hash32(value: &str) -> Option<NativeHash32> {
    if value.bytes().any(|byte| byte.is_ascii_uppercase()) {
        return None;
    }
    crate::bytes32::decode_hex(value).map(NativeHash32)
}
