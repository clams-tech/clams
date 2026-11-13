#![doc = "Decoding of phoenixd native responses."]

use super::{DecodeError, DecodedResponse, Limits, Profile, Request, Response, page};

#[doc = r" Decode one retained Phoenixd HTTP response without I/O or accounting policy."]
#[doc = r""]
#[doc = r" The supplied profile is retained in the result. Payment records borrow exact"]
#[doc = r" byte slices; their amounts are whole satoshis because v0.9.1 drops"]
#[doc = r" millisatoshi precision. Short and empty pages never establish completeness."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects invalid byte/status/top-level JSON bounds or excessive payment"]
#[doc = r" counts. Individual"]
#[doc = r" malformed payment entries remain ordered review records instead of failing"]
#[doc = r" or disappearing."]
pub fn decode_response<'a>(
    profile: Profile,
    request: &Request,
    status: u16,
    bytes: &'a [u8],
    limits: Limits,
) -> Result<DecodedResponse<'a>, DecodeError> {
    if bytes.len() > limits.payload_bytes {
        return Err(DecodeError::PayloadTooLarge);
    }
    if !(200..=299).contains(&status) {
        return Err(DecodeError::HttpStatus);
    }
    let response = match request {
        Request::IncomingPayments(request) => Response::IncomingPage(page::decode(
            bytes,
            *request,
            limits.page_records,
            page::Direction::Incoming,
        )?),
        Request::OutgoingPayments(request) => Response::OutgoingPage(page::decode(
            bytes,
            *request,
            limits.page_records,
            page::Direction::Outgoing,
        )?),
    };
    Ok(DecodedResponse { profile, response })
}
