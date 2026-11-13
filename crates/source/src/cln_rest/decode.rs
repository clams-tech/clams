#![doc = "Decoding of Core Lightning REST responses."]
use super::{
    DecodeError, DecodedResponse, Limits, NodeInfo, Request, Response, page, peer_channels,
};
use crate::Cause;
use crate::native_json;
use bitcoin::Network;
use serde_json::{Map, Value};

#[doc = r" Decodes a retained HTTP response without I/O or accounting policy."]
#[doc = r""]
#[doc = r" Record slices borrow the exact original body. Callers must retain the whole"]
#[doc = r" response and request before this call, including failed responses. A checked"]
#[doc = r" node identity remains a provider assertion; compare it with configuration"]
#[doc = r" before ingesting any subsequent records. Native records still require source"]
#[doc = r" normalization and explicit economic ownership."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects byte bounds, non-success status, malformed or duplicate-key JSON,"]
#[doc = r" oversized pages, unsupported modeled fields, and missing, out-of-range,"]
#[doc = r" unordered, or exhausted native update positions. Failure returns no partial"]
#[doc = r" page or cursor. Empty and short pages never establish complete history."]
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
        Request::GetInfo => node_info(bytes).map(Response::GetInfo),
        Request::ListChannelMoves(page_request) => {
            page::decode_created(bytes, page::CreatedKind::ChannelMoves, *page_request)
                .map(Response::ChannelMoves)
        }
        Request::ListChainMoves(page_request) => {
            page::decode_created(bytes, page::CreatedKind::ChainMoves, *page_request)
                .map(Response::ChainMoves)
        }
        Request::ListPeerChannels(snapshot) => {
            peer_channels::decode(bytes, *snapshot).map(Response::PeerChannels)
        }
        Request::ListFunds(request) => {
            super::snapshot::decode(bytes, "outputs", *request).map(Response::Funds)
        }
        Request::ListTransactions(request) => {
            super::snapshot::decode(bytes, "transactions", *request).map(Response::Transactions)
        }
        Request::ListClosedChannels(request) => {
            super::snapshot::decode(bytes, "closedchannels", *request).map(Response::ClosedChannels)
        }
        Request::ListInvoices(page_request) => {
            page::decode(bytes, page::Kind::Invoices, *page_request).map(Response::Invoices)
        }
        Request::ListForwards(page_request) => {
            page::decode(bytes, page::Kind::Forwards, *page_request).map(Response::Forwards)
        }
        Request::ListSendPays(page_request) => {
            page::decode(bytes, page::Kind::SendPays, *page_request).map(Response::SendPays)
        }
    }?;
    Ok(DecodedResponse { response })
}

fn node_info(bytes: &[u8]) -> Result<NodeInfo, DecodeError> {
    let object = native_json::object(bytes).map_err(DecodeError::InvalidJson)?;
    let id = text(&object, "id")?;
    if id.len() != 66 {
        return Err(DecodeError::InvalidField(Cause::Rejected));
    }
    let id = id
        .parse()
        .map_err(|error| DecodeError::InvalidField(Cause::from(error)))?;
    let network = match text(&object, "network")? {
        "bitcoin" => Network::Bitcoin,
        "testnet" => Network::Testnet,
        "testnet4" => Network::Testnet4,
        "signet" => Network::Signet,
        "regtest" => Network::Regtest,
        _ => return Err(DecodeError::InvalidField(Cause::Rejected)),
    };
    let version = text(&object, "version")?;
    if version.is_empty() || version.len() > 128 || !version.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(DecodeError::InvalidField(Cause::Rejected));
    }
    let blockheight = match object.get("blockheight") {
        None => None,
        Some(value) => {
            let height = value
                .as_u64()
                .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
            Some(
                u32::try_from(height)
                    .map_err(|error| DecodeError::InvalidField(Cause::from(error)))?,
            )
        }
    };
    Ok(NodeInfo {
        id,
        network,
        version: version.to_owned(),
        blockheight,
    })
}

fn text<'a>(object: &'a Map<String, Value>, key: &str) -> Result<&'a str, DecodeError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .ok_or(DecodeError::InvalidField(Cause::Rejected))
}
