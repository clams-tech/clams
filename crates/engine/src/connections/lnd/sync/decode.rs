#![doc = "Decodes LND provider rows into typed facts."]

use bitcoin::OutPoint;
use clams_source::lnd_rest::{ForwardPageCursor, Request};
use clams_storage_sqlite::api::catalogue::LndTransport;

pub(in crate::connections::lnd) struct Row {
    pub(in crate::connections::lnd) original: Vec<u8>,
    pub(in crate::connections::lnd) key: u64,
}

pub(in crate::connections::lnd) struct ChannelRow {
    pub(in crate::connections::lnd) original: Vec<u8>,
    pub(in crate::connections::lnd) source_id: String,
    pub(in crate::connections::lnd) outpoint: OutPoint,
    pub(in crate::connections::lnd) short_channel_id: Option<u64>,
}

pub(super) enum Decoded {
    Info {
        id: bitcoin::secp256k1::PublicKey,
        network: bitcoin::Network,
        version: String,
    },
    Rows {
        rows: Vec<Row>,
        next: u64,
    },
    Forwards {
        rows: Vec<Row>,
        next: ForwardPageCursor,
    },
    Transactions {
        rows: Vec<Vec<u8>>,
    },
    Channels {
        rows: Vec<ChannelRow>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub(super) enum DecodeFailure {
    #[error("LND response exceeds the byte limit")]
    TooLarge,
    #[error("LND response is not a valid page")]
    Invalid,
}

pub(super) const fn request_name(request: &Request) -> &'static str {
    match request {
        Request::GetInfo => "GetInfo",
        Request::ListInvoices(_) => "ListInvoices",
        Request::ListPayments(_) => "ListPayments",
        Request::ForwardingHistory(_) => "ForwardingHistory",
        Request::GetTransactions(_) => "GetTransactions",
        Request::ListChannels(_) => "ListChannels",
        Request::ClosedChannels(_) => "ClosedChannels",
    }
}

pub(super) fn decode(
    transport: LndTransport,
    request: &Request,
    body: &[u8],
    max_bytes: usize,
) -> Result<Decoded, DecodeFailure> {
    match transport {
        LndTransport::Rest => rest(request, body, max_bytes),
        LndTransport::Grpc | LndTransport::Lnc => grpc(request, body, max_bytes),
        _ => Err(DecodeFailure::Invalid),
    }
}

fn rows<'a>(items: impl Iterator<Item = (&'a [u8], u64)>) -> Vec<Row> {
    items
        .map(|(original, key)| Row {
            original: original.to_vec(),
            key,
        })
        .collect()
}

fn canonical_rows(
    items: impl Iterator<Item = (Result<Vec<u8>, clams_source::lnd_grpc::DecodeError>, u64)>,
) -> Result<Vec<Row>, DecodeFailure> {
    items
        .map(|(original, key)| {
            original
                .map(|original| Row { original, key })
                .map_err(|error| {
                    too_large(
                        &error,
                        &clams_source::lnd_grpc::DecodeError::PayloadTooLarge,
                    )
                })
        })
        .collect()
}

fn too_large<E: PartialEq>(error: &E, oversized: &E) -> DecodeFailure {
    if error == oversized {
        DecodeFailure::TooLarge
    } else {
        DecodeFailure::Invalid
    }
}

fn rest(request: &Request, body: &[u8], max_bytes: usize) -> Result<Decoded, DecodeFailure> {
    use clams_source::lnd_rest::{DecodeError, Limits, Response, decode_response};
    let Ok(limits) = Limits::new(max_bytes) else {
        return Err(DecodeFailure::Invalid);
    };
    let decoded = decode_response(request, 200, body, limits)
        .map_err(|error| too_large(&error, &DecodeError::PayloadTooLarge))?;
    Ok(match decoded.response {
        Response::GetInfo(info) => Decoded::Info {
            id: info.id,
            network: info.network,
            version: info.version,
        },
        Response::Invoices(page) => Decoded::Rows {
            rows: rows(page.records().iter().map(|r| (r.original(), r.add_index()))),
            next: page.next_offset(),
        },
        Response::Payments(page) => Decoded::Rows {
            rows: rows(
                page.records()
                    .iter()
                    .map(|r| (r.original(), r.payment_index())),
            ),
            next: page.next_offset(),
        },
        Response::Forwards(page) => Decoded::Forwards {
            rows: rows(
                page.records()
                    .iter()
                    .map(|r| (r.original(), r.timestamp_ns())),
            ),
            next: page.next_cursor(),
        },
        Response::Transactions(page) => Decoded::Transactions {
            rows: page
                .records()
                .iter()
                .map(|r| r.original().to_vec())
                .collect(),
        },
        Response::OpenChannels(snapshot) => Decoded::Channels {
            rows: snapshot
                .records()
                .iter()
                .map(|r| {
                    r.canonical_open()
                        .map(|original| channel_row(r, original))
                        .map_err(|error| too_large(&error, &DecodeError::PayloadTooLarge))
                })
                .collect::<Result<_, _>>()?,
        },
        Response::ClosedChannels(snapshot) => Decoded::Channels {
            rows: snapshot
                .records()
                .iter()
                .map(|r| channel_row(r, r.original().to_vec()))
                .collect(),
        },
    })
}

fn channel_row(
    record: &clams_source::lnd_rest::ChannelSnapshotRecord<'_>,
    original: Vec<u8>,
) -> ChannelRow {
    ChannelRow {
        original,
        source_id: record.source_id().as_str().to_owned(),
        outpoint: record.funding_outpoint(),
        short_channel_id: record.short_channel_id(),
    }
}

fn grpc(request: &Request, body: &[u8], max_bytes: usize) -> Result<Decoded, DecodeFailure> {
    use clams_source::lnd_grpc::{DecodeError, Limits, Response, decode_response};
    let Ok(limits) = Limits::new(max_bytes) else {
        return Err(DecodeFailure::Invalid);
    };
    let decoded = decode_response(request, body, limits)
        .map_err(|error| too_large(&error, &DecodeError::PayloadTooLarge))?;
    Ok(match decoded.response {
        Response::ClosedChannels(snapshot) => Decoded::Channels {
            rows: snapshot
                .rows()
                .iter()
                .map(|r| grpc_channel_row(r, r.original().to_vec()))
                .collect(),
        },
        Response::OpenChannels(snapshot) => Decoded::Channels {
            rows: snapshot
                .rows()
                .iter()
                .map(|r| {
                    r.canonical_open()
                        .map(|original| grpc_channel_row(r, original))
                        .map_err(|error| too_large(&error, &DecodeError::PayloadTooLarge))
                })
                .collect::<Result<_, _>>()?,
        },
        Response::Transactions(page) => Decoded::Transactions {
            rows: page.rows().iter().map(|r| r.original().to_vec()).collect(),
        },
        Response::Forwards(page) => {
            let next = page.next_cursor();
            let rows = rows(page.rows().iter().map(|r| (r.original(), r.timestamp_ns())));
            Decoded::Forwards { rows, next }
        }
        Response::Payments(page) => {
            let next = page.next_offset();
            let rows = canonical_rows(
                page.rows()
                    .iter()
                    .map(|r| (r.canonical(), r.payment_index())),
            )?;
            Decoded::Rows { rows, next }
        }
        Response::Invoices(page) => {
            let next = page.next_offset();
            let rows = canonical_rows(page.rows().iter().map(|r| (r.canonical(), r.add_index())))?;
            Decoded::Rows { rows, next }
        }
        Response::GetInfo(info) => Decoded::Info {
            id: info.id,
            network: info.network,
            version: info.version,
        },
    })
}

fn grpc_channel_row(
    record: &clams_source::lnd_grpc::ChannelRecord<'_>,
    original: Vec<u8>,
) -> ChannelRow {
    ChannelRow {
        original,
        source_id: record.source_id().as_str().to_owned(),
        outpoint: record.funding_outpoint(),
        short_channel_id: record.short_channel_id(),
    }
}
