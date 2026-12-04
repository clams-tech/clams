#![doc = "Phoenixd payment page requests and decoding."]

use super::{PhoenixdConnectionError, types::Active};
use crate::cause::because;
use clams_phoenixd::PaymentPage;
use clams_source::phoenixd_native::{
    self as native, PaymentIdentity, PaymentPageRequest, PaymentReviewReason, PaymentRow, Profile,
    Request, Response, ReviewRecord,
};
use clams_storage_sqlite::{PhoenixdDirection, PhoenixdPayment};
use sha2::{Digest as _, Sha256};

const MSAT_PER_SAT: u64 = 1_000;
const MAX_LABEL_CHARS: usize = 64;

pub(super) struct Requests {
    pub(super) native: Request,
    pub(super) transport: clams_phoenixd::Request,
}

pub(super) struct DecodedPage {
    pub(super) payments: Vec<PhoenixdPayment>,
    pub(super) newest_completed_at: Option<u64>,
    pub(super) fills_limit: bool,
}

pub(super) fn requests(active: &Active) -> Result<Requests, PhoenixdConnectionError> {
    let (from, offset) = (active.traversal.from, active.traversal.offset);
    let page = PaymentPageRequest::new(from, super::PAGE_SIZE, offset)
        .map_err(because(PhoenixdConnectionError::InvalidConfiguration))?;
    let transport_page = PaymentPage::new(from, super::PAGE_SIZE, offset)
        .map_err(because(PhoenixdConnectionError::InvalidConfiguration))?;
    Ok(match active.direction {
        PhoenixdDirection::Incoming => Requests {
            native: Request::IncomingPayments(page),
            transport: clams_phoenixd::Request::IncomingPayments(transport_page),
        },
        PhoenixdDirection::Outgoing => Requests {
            native: Request::OutgoingPayments(page),
            transport: clams_phoenixd::Request::OutgoingPayments(transport_page),
        },
    })
}

pub(super) fn decode(
    request: &Request,
    body: &[u8],
) -> Result<DecodedPage, PhoenixdConnectionError> {
    let limits = native::Limits::new(super::MAX_RESPONSE_BYTES, super::PAGE_SIZE)
        .map_err(because(PhoenixdConnectionError::InvalidConfiguration))?;
    let decoded = native::decode_response(Profile::PhoenixdV091, request, 200, body, limits)
        .map_err(because(PhoenixdConnectionError::InvalidResponse))?;
    let (Response::IncomingPage(page) | Response::OutgoingPage(page)) = decoded.response;
    let direction = match request {
        Request::OutgoingPayments(_) => PhoenixdDirection::Outgoing,
        Request::IncomingPayments(_) => PhoenixdDirection::Incoming,
    };
    let mut payments = Vec::new();
    for record in page.records() {
        match record.payment() {
            Some(row) if row.is_paid => payments.push(typed(direction, row, record.original())),
            Some(_) => {}
            None => payments.push(unsupported(direction, record)),
        }
    }
    Ok(DecodedPage {
        newest_completed_at: payments
            .iter()
            .filter_map(|payment| payment.completed_at_ms)
            .max(),
        payments,
        fills_limit: page.fills_limit(),
    })
}

fn typed(direction: PhoenixdDirection, row: &PaymentRow, original: &[u8]) -> PhoenixdPayment {
    PhoenixdPayment {
        provider_id: match row.identity {
            PaymentIdentity::Incoming(hash) => hash.0.to_vec(),
            PaymentIdentity::Outgoing(id) => id.to_vec(),
            _ => Sha256::digest(original).to_vec(),
        },
        direction,
        subtype: row.subtype.clone(),
        supported: true,
        payment_hash: row.payment_hash.map(|hash| hash.0),
        amount_msat: row.amount_sat.saturating_mul(MSAT_PER_SAT),
        fees_msat: Some(row.fees_msat),
        created_at_ms: row.created_at,
        completed_at_ms: row.completed_at,
        record: original.to_vec(),
    }
}

fn unsupported(direction: PhoenixdDirection, record: &ReviewRecord<'_>) -> PhoenixdPayment {
    let reason = record.reason();
    let provider_id = match record.identity() {
        Some(PaymentIdentity::Incoming(hash))
            if reason != PaymentReviewReason::DuplicateIdentity =>
        {
            hash.0.to_vec()
        }
        Some(PaymentIdentity::Outgoing(id)) if reason != PaymentReviewReason::DuplicateIdentity => {
            id.to_vec()
        }
        _ => Sha256::digest(record.original()).to_vec(),
    };
    PhoenixdPayment {
        provider_id,
        direction,
        subtype: native_label(record.original(), reason),
        supported: false,
        payment_hash: None,
        amount_msat: 0,
        fees_msat: None,
        created_at_ms: 0,
        completed_at_ms: None,
        record: record.original().to_vec(),
    }
}

fn native_label(original: &[u8], reason: PaymentReviewReason) -> String {
    let value = serde_json::from_slice::<serde_json::Value>(original);
    if let Ok(value) = &value {
        for key in ["subType", "type"] {
            if let Some(text) = value.get(key).and_then(serde_json::Value::as_str) {
                return text.chars().take(MAX_LABEL_CHARS).collect();
            }
        }
    }
    match reason {
        PaymentReviewReason::MalformedRecord => "malformed",
        PaymentReviewReason::MissingIdentity => "missing_identity",
        PaymentReviewReason::InvalidIdentity => "invalid_identity",
        PaymentReviewReason::MissingDiscriminator => "missing_discriminator",
        PaymentReviewReason::UnsupportedDiscriminator => "unsupported_discriminator",
        PaymentReviewReason::MissingSubtype => "missing_subtype",
        PaymentReviewReason::UnsupportedSubtype => "unsupported_subtype",
        PaymentReviewReason::DuplicateIdentity => "duplicate_identity",
        PaymentReviewReason::LossyAmount | _ => "unsupported",
    }
    .to_owned()
}
