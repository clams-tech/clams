#![doc = "Decodes Core Lightning provider pages and rows into typed facts."]

use bitcoin::OutPoint;
use clams_source::cln_rest::{
    DecodeError, DecodedResponse, Limits, Request, Response, decode_response,
};
use clams_storage_sqlite::api::catalogue::CoreLnTransport;

pub(in crate::connections::core_ln) struct Row {
    pub(in crate::connections::core_ln) original: Vec<u8>,
    pub(in crate::connections::core_ln) created_index: u64,
    pub(in crate::connections::core_ln) updated_index: u64,
}

pub(super) struct Page {
    pub(super) rows: Vec<Row>,
    pub(super) next_start: u64,
    pub(super) full: bool,
}

pub(super) enum Decoded {
    Info {
        id: bitcoin::secp256k1::PublicKey,
        network: bitcoin::Network,
        blockheight: Option<u32>,
    },
    Page(Page),
    Rows(Vec<(OutPoint, Vec<u8>)>),
    Transactions(Vec<Vec<u8>>),
}

#[derive(Debug, thiserror::Error)]
pub(super) enum DecodeFailure {
    #[error("Core Lightning response exceeds the byte limit")]
    TooLarge,
    #[error("Core Lightning response is not a valid answer")]
    Invalid(#[source] DecodeError),
    #[error("Core Lightning Commando envelope is not a valid answer")]
    Envelope(#[source] clams_source::cln_commando::DecodeError),
    #[error("Core Lightning response names an invalid outpoint")]
    Outpoint(#[source] bitcoin::blockdata::transaction::ParseOutPointError),
}

fn page<R>(records: &[R], next_start: u64, full: bool, row: impl Fn(&R) -> Row) -> Decoded {
    Decoded::Page(Page {
        rows: records.iter().map(row).collect(),
        next_start,
        full,
    })
}

fn outpoint(identity: &str) -> Result<OutPoint, DecodeFailure> {
    identity.parse().map_err(DecodeFailure::Outpoint)
}

#[doc = r" The Commando JSON-RPC id of one request, identical for the fetch and its decode."]
pub(super) fn work_id(request: &Request) -> u64 {
    clams_source::cln_commando::request_id(&format!(
        "cln-sync:{}:{}",
        request.method(),
        request.parameters()
    ))
}

fn decode_envelope<'a>(
    transport: CoreLnTransport,
    request: &Request,
    body: &'a [u8],
    max_bytes: usize,
) -> Result<DecodedResponse<'a>, DecodeFailure> {
    use clams_source::cln_commando::DecodeError as Envelope;
    match transport {
        CoreLnTransport::Rest => {
            let limits = Limits::new(max_bytes).map_err(DecodeFailure::Invalid)?;
            decode_response(request, 200, body, limits).map_err(|error| {
                if error == DecodeError::PayloadTooLarge {
                    DecodeFailure::TooLarge
                } else {
                    DecodeFailure::Invalid(error)
                }
            })
        }
        CoreLnTransport::Commando => {
            clams_source::cln_commando::decode_response(request, work_id(request), body, max_bytes)
                .map_err(|error| {
                    if error == Envelope::PayloadTooLarge {
                        DecodeFailure::TooLarge
                    } else {
                        DecodeFailure::Envelope(error)
                    }
                })
        }
        _ => Err(DecodeFailure::Invalid(DecodeError::InvalidLimits)),
    }
}

pub(super) fn decode(
    transport: CoreLnTransport,
    request: &Request,
    body: &[u8],
    max_bytes: usize,
) -> Result<Decoded, DecodeFailure> {
    let decoded = decode_envelope(transport, request, body, max_bytes)?;
    Ok(match decoded.response {
        Response::GetInfo(info) => Decoded::Info {
            id: info.id,
            network: info.network,
            blockheight: info.blockheight,
        },
        Response::ChannelMoves(created) | Response::ChainMoves(created) => page(
            created.records(),
            created.next_start(),
            created.fills_limit(),
            |record| Row {
                original: record.original().to_vec(),
                created_index: record.created_index(),
                updated_index: record.created_index(),
            },
        ),
        Response::Invoices(updated) | Response::Forwards(updated) | Response::SendPays(updated) => {
            page(
                updated.records(),
                updated.next_start(),
                updated.fills_limit(),
                |record| Row {
                    original: record.original().to_vec(),
                    created_index: record.created_index(),
                    updated_index: record.updated_index(),
                },
            )
        }
        Response::PeerChannels(snapshot) => Decoded::Rows(
            snapshot
                .records()
                .iter()
                .map(|record| (record.outpoint(), record.original().to_vec()))
                .collect(),
        ),
        Response::Funds(snapshot) | Response::ClosedChannels(snapshot) => Decoded::Rows(
            snapshot
                .records()
                .iter()
                .map(|record| Ok((outpoint(record.identity())?, record.original().to_vec())))
                .collect::<Result<_, DecodeFailure>>()?,
        ),
        Response::Transactions(snapshot) => Decoded::Transactions(
            snapshot
                .records()
                .iter()
                .map(|record| record.original().to_vec())
                .collect(),
        ),
    })
}

