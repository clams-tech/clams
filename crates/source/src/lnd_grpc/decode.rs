#![doc = r" Request dispatch for bounded LND gRPC response decoding."]

use super::channels::{closed_channels, open_channels};
use super::forward::forward_page;
use super::get_info::get_info;
use super::invoice::invoice_page;
use super::model::{DecodeError, DecodedResponse, Limits, Response};
use super::payment::payment_page;
use super::transaction::transaction_page;
use crate::lnd_rest::Request;

#[doc = r" Decodes a retained LND gRPC response without I/O or accounting policy."]
#[doc = r""]
#[doc = r" Record slices borrow the exact nested message bytes from the caller's"]
#[doc = r" buffer, which must be retained for the lifetime of the result. The byte"]
#[doc = r" bound is checked before any parsing or hashing. A checked node identity"]
#[doc = r" remains a provider assertion; compare it with configuration before"]
#[doc = r" ingesting any subsequent records. Native records still require source"]
#[doc = r" normalization and explicit economic ownership."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects byte bounds, unsupported request shapes, malformed wire or"]
#[doc = r" envelope bytes, duplicate non-repeated protocol fields, oversized pages,"]
#[doc = r" and invalid native positions or first/last offset agreement. Failure"]
#[doc = r" returns no partial page or cursor."]
#[must_use = "decoding can fail"]
pub fn decode_response<'a>(
    request: &Request,
    bytes: &'a [u8],
    limits: Limits,
) -> Result<DecodedResponse<'a>, DecodeError> {
    if bytes.len() > limits.max_payload_bytes {
        return Err(DecodeError::PayloadTooLarge);
    }
    let response = match request {
        Request::GetInfo => Response::GetInfo(get_info(bytes)?),
        Request::ListInvoices(page_request) => {
            Response::Invoices(invoice_page(bytes, *page_request)?)
        }
        Request::ListPayments(page_request) => {
            Response::Payments(payment_page(bytes, *page_request)?)
        }
        Request::ForwardingHistory(page_request) => {
            Response::Forwards(forward_page(bytes, *page_request)?)
        }
        Request::GetTransactions(page_request) => {
            Response::Transactions(transaction_page(bytes, *page_request, limits)?)
        }
        Request::ListChannels(snapshot_request) => {
            Response::OpenChannels(open_channels(bytes, *snapshot_request)?)
        }
        Request::ClosedChannels(snapshot_request) => {
            Response::ClosedChannels(closed_channels(bytes, *snapshot_request)?)
        }
    };
    Ok(DecodedResponse { response })
}
