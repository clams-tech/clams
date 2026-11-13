#![doc = "Decoding of LND REST responses."]
use super::{
    DecodeError, DecodedResponse, Limits, NodeInfo, Request, Response, channel_snapshot,
    forward_page, invoice_page, payment_page, transaction_page,
};
use crate::Cause;
use crate::native_json;
use bitcoin::Network;
use serde_json::{Map, Value};

#[doc = r" Decodes a retained LND HTTP response without I/O or accounting policy."]
#[doc = r""]
#[doc = r" Record slices borrow the exact original body. Callers must retain the whole"]
#[doc = r" response and request before this call, including failed responses. A checked"]
#[doc = r" node identity remains a provider assertion; compare it with configuration"]
#[doc = r" before ingesting any subsequent records. Native records still require source"]
#[doc = r" normalization and explicit economic ownership."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects byte bounds, non-success status, malformed or duplicate-key JSON,"]
#[doc = r" oversized pages, unsupported modeled fields, and invalid native positions."]
#[doc = r" Failure returns no partial page or cursor."]
pub fn decode_response<'a>(
    request: &Request,
    status: u16,
    bytes: &'a [u8],
    limits: Limits,
) -> Result<DecodedResponse<'a>, DecodeError> {
    if bytes.len() > limits.max_payload_bytes {
        return Err(DecodeError::PayloadTooLarge);
    }
    if !(200..=299).contains(&status) {
        return Err(DecodeError::HttpStatus);
    }
    let response = match request {
        Request::GetInfo => Response::GetInfo(node_info(bytes)?),
        Request::ListInvoices(page_request) => {
            Response::Invoices(invoice_page::decode(bytes, *page_request)?)
        }
        Request::ListPayments(page_request) => {
            Response::Payments(payment_page::decode(bytes, *page_request)?)
        }
        Request::ForwardingHistory(page_request) => {
            Response::Forwards(forward_page::decode(bytes, *page_request)?)
        }
        Request::GetTransactions(page_request) => {
            Response::Transactions(transaction_page::decode(bytes, *page_request)?)
        }
        Request::ListChannels(snapshot_request) => {
            Response::OpenChannels(channel_snapshot::decode_open(bytes, *snapshot_request)?)
        }
        Request::ClosedChannels(snapshot_request) => {
            Response::ClosedChannels(channel_snapshot::decode_closed(bytes, *snapshot_request)?)
        }
    };
    Ok(DecodedResponse { response })
}

fn node_info(bytes: &[u8]) -> Result<NodeInfo, DecodeError> {
    let object = native_json::object(bytes).map_err(DecodeError::InvalidJson)?;
    let id = text(&object, "identity_pubkey")?;
    if id.len() != 66 {
        return Err(DecodeError::InvalidField(Cause::Rejected));
    }
    let id = id
        .parse()
        .map_err(|error| DecodeError::InvalidField(Cause::from(error)))?;
    let network = active_network(&object)?;
    let version = text(&object, "version")?;
    if version.is_empty()
        || version.len() > 128
        || !version
            .bytes()
            .all(|byte| byte.is_ascii_graphic() || byte == b' ')
    {
        return Err(DecodeError::InvalidField(Cause::Rejected));
    }
    Ok(NodeInfo {
        id,
        network,
        version: version.to_owned(),
    })
}

fn active_network(object: &Map<String, Value>) -> Result<Network, DecodeError> {
    let chains = object
        .get("chains")
        .and_then(Value::as_array)
        .filter(|chains| chains.len() == 1)
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    let chain = chains
        .first()
        .and_then(Value::as_object)
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    if text(chain, "chain")? != "bitcoin" {
        return Err(DecodeError::InvalidField(Cause::Rejected));
    }
    match text(chain, "network")? {
        "mainnet" => Ok(Network::Bitcoin),
        "testnet" => Ok(Network::Testnet),
        "testnet4" => Ok(Network::Testnet4),
        "signet" => Ok(Network::Signet),
        "regtest" => Ok(Network::Regtest),
        _ => Err(DecodeError::InvalidField(Cause::Rejected)),
    }
}

fn text<'a>(object: &'a Map<String, Value>, key: &str) -> Result<&'a str, DecodeError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .ok_or(DecodeError::InvalidField(Cause::Rejected))
}
