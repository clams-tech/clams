#![doc = r" NWC list rows paired with the exact JSON object the wallet service sent for each."]

use super::nwc_payment::{legacy_payment_fact, payment_fact};
use super::{NormalizeError, NwcPaymentFact};
use crate::Cause;
use crate::nwc::{
    Candidate, Limits, ListTransactionsRequest, MAX_RESPONSE_BYTES, Request, Response,
    decode_response,
};
use serde_json::Value;

#[doc = r" One list row as a payment fact and the JSON object it was decoded from."]
#[derive(Clone, PartialEq, Eq)]
pub struct NwcListRecord {
    #[doc = r" Decoded provider record."]
    pub fact: NwcPaymentFact,
    #[doc = r" The row's own JSON object, re-serialized without the surrounding response."]
    pub original: Vec<u8>,
}

fn fact(candidate: Candidate) -> NwcPaymentFact {
    match candidate {
        Candidate::Common(record) => payment_fact(record),
        Candidate::LegacyBolt11(record) => legacy_payment_fact(record),
    }
}

fn invalid(cause: impl Into<Cause>) -> NormalizeError {
    NormalizeError::InvalidNwcLookup(cause.into())
}

#[doc = r" Decodes one list response into its rows. A method-bound provider error returns `None`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects malformed pages and rows; no partial page is returned."]
pub fn decode_list_records(
    request: ListTransactionsRequest,
    bytes: &[u8],
) -> Result<Option<Vec<NwcListRecord>>, NormalizeError> {
    let limits = Limits::new(MAX_RESPONSE_BYTES).map_err(invalid)?;
    let decoded =
        decode_response(&Request::ListTransactions(request), bytes, limits).map_err(invalid)?;
    let Response::ListTransactions(result) = decoded.response else {
        return Err(NormalizeError::UnsuccessfulNwcLookup);
    };
    let Ok(page) = result else {
        return Ok(None);
    };
    let envelope = crate::native_json::object(bytes).map_err(invalid)?;
    let originals = envelope
        .get("result")
        .and_then(|result| result.get("transactions"))
        .and_then(Value::as_array)
        .ok_or_else(|| invalid(Cause::Rejected))?;
    if originals.len() != page.transactions.len() {
        return Err(invalid(Cause::Rejected));
    }
    page.transactions
        .into_iter()
        .zip(originals)
        .map(|(candidate, original)| {
            Ok(NwcListRecord {
                fact: fact(candidate),
                original: serde_json::to_vec(original).map_err(invalid)?,
            })
        })
        .collect::<Result<Vec<_>, NormalizeError>>()
        .map(Some)
}

#[doc = r" Decodes one stored row back into its payment fact."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects bytes that are not a row of the pinned NWC record profile."]
pub fn decode_stored_record(original: &[u8]) -> Result<NwcPaymentFact, NormalizeError> {
    crate::nwc::decode_stored_candidate(original)
        .map(fact)
        .map_err(invalid)
}
