#![doc = "Offline import and preview of raw LND JSON exports into the native archive."]

mod indexed;
mod transactions;

use bitcoin::Network;
use clams_ledger::{ConnectionId, OnchainSourceId};
use clams_source::lnd_rest::{LndImportDataset, LndImportRecords, decode_import_dataset};
use clams_storage_sqlite::api::catalogue::{ConnectionSettings, LndTransport};
use clams_storage_sqlite::api::{ConnectionKind, StorageError};
use clams_storage_sqlite::{LndChannelState, LndRecordEncoding, LndRecordKind};
use serde::Serialize;
use thiserror::Error;

use super::LndConnectionError;
use super::chain_fill::LndChainFill;
use crate::Engine;
use crate::connections::node_connection::offline_import::{
    CHECKPOINT_CHUNK, MAX_IMPORT_BYTES, NodeJsonImportPreview, TargetRejection,
    load_active_settings, resolve_network,
};

#[doc = "Read-only preview of an offline LND JSON import."]
pub type LndJsonImportPreview = NodeJsonImportPreview;

#[doc = "One offline LND JSON export file and its target connection and dataset."]
#[non_exhaustive]
#[derive(Debug)]
pub struct LndJsonImportRequest<'a> {
    #[doc = "Active LND connection that owns the exported records."]
    pub connection_id: ConnectionId,
    #[doc = "Native LND dataset carried by `bytes`."]
    pub dataset: LndImportDataset,
    #[doc = "Bitcoin network for the first import on an unconfigured LND connection; defaults to `Network::Bitcoin`."]
    pub network: Option<Network>,
    #[doc = "Raw UTF-8 JSON bytes (top-level array or native REST response object), within 64 MiB."]
    pub bytes: &'a [u8],
    #[doc = "Optional Bitcoin onchain source used to hydrate missing transaction bytes, channel transactions and prevouts."]
    pub hydrate: Option<OnchainSourceId>,
}

impl<'a> LndJsonImportRequest<'a> {
    #[doc = "Builds an offline LND JSON import request."]
    #[must_use]
    pub const fn new(
        connection_id: ConnectionId,
        dataset: LndImportDataset,
        bytes: &'a [u8],
    ) -> Self {
        Self {
            connection_id,
            dataset,
            network: None,
            bytes,
            hydrate: None,
        }
    }

    #[doc = "Sets the fallback Bitcoin network for an unconfigured LND connection."]
    #[must_use]
    pub const fn with_network(mut self, network: Option<Network>) -> Self {
        self.network = network;
        self
    }

    #[doc = "Sets the Bitcoin onchain source used to hydrate missing channel funding or transaction bytes."]
    #[must_use]
    pub const fn with_hydrate(mut self, hydrate: Option<OnchainSourceId>) -> Self {
        self.hydrate = hydrate;
        self
    }
}

#[doc = "Outcome of an applied offline LND JSON import."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct LndJsonImportReceipt {
    #[doc = "Bitcoin network bound to the connection."]
    pub network: Network,
    #[doc = "Records written or checked in this import."]
    pub records: usize,
    #[doc = "Whether the archive changed."]
    pub changed: bool,
    #[doc = "Inactive or unconfirmed rows skipped."]
    pub skipped: usize,
    #[doc = "Rows stored for review or lacking raw transaction bytes."]
    pub review_rows: usize,
    #[doc = "Missing channel transactions requested and committed when hydration ran."]
    pub chain_fill_requested: Option<u64>,
    #[doc = "Confirmed channel transactions committed when hydration ran."]
    pub chain_fill_committed: Option<u64>,
}

#[doc = "Why an offline LND JSON import was rejected."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum LndJsonImportError {
    #[doc = "Connection state, network, dataset or encoding constraint was violated."]
    #[error("{0}")]
    Invalid(&'static str),
    #[doc = "The JSON export failed LND structure or identity decoding."]
    #[error(transparent)]
    Decode(#[from] clams_source::lnd_rest::DecodeError),
    #[doc = "A wallet transaction row failed consensus or native field decoding."]
    #[error(transparent)]
    Transaction(#[from] clams_source::transactions::TransactionDecodeError),
    #[doc = "Hydrating missing chain data from the selected onchain source failed."]
    #[error("chain hydration failed: {0}")]
    Hydrate(String),
    #[doc = "Reading existing channel push metadata failed."]
    #[error(transparent)]
    Connection(#[from] LndConnectionError),
    #[doc = "The archive rejected the write or could not be read."]
    #[error(transparent)]
    Storage(#[from] StorageError),
}

pub(super) fn preview(
    engine: &Engine,
    request: &LndJsonImportRequest<'_>,
) -> Result<LndJsonImportPreview, LndJsonImportError> {
    let network = resolve_target(engine, request)?;
    let decoded = decode_import_dataset(request.dataset, request.bytes, MAX_IMPORT_BYTES)?;
    let snapshot_kind = match request.dataset {
        LndImportDataset::OpenChannels => Some(LndRecordKind::Channels(LndChannelState::Open)),
        LndImportDataset::ClosedChannels => Some(LndRecordKind::Channels(LndChannelState::Closed)),
        LndImportDataset::Invoices
        | LndImportDataset::Payments
        | LndImportDataset::Forwards
        | LndImportDataset::Transactions => None,
    };
    let counts = indexed::inspect_decoded(&decoded)?;
    Ok(NodeJsonImportPreview::build(
        engine,
        request.connection_id,
        network,
        snapshot_kind,
        counts,
    )?)
}

pub(super) fn apply(
    engine: &mut Engine,
    request: &LndJsonImportRequest<'_>,
) -> Result<LndJsonImportReceipt, LndJsonImportError> {
    let network = resolve_target(engine, request)?;
    let decoded = decode_import_dataset(request.dataset, request.bytes, MAX_IMPORT_BYTES)?;
    match decoded {
        LndImportRecords::Invoices(rows) => indexed::import_indexed(
            engine,
            request.connection_id,
            network,
            &rows,
            indexed::Indexed::Invoice,
        ),
        LndImportRecords::Payments(rows) => indexed::import_indexed(
            engine,
            request.connection_id,
            network,
            &rows,
            indexed::Indexed::Payment,
        ),
        LndImportRecords::Forwards(rows) => indexed::import_indexed(
            engine,
            request.connection_id,
            network,
            &rows,
            indexed::Indexed::Forward,
        ),
        LndImportRecords::OpenChannels(rows) => indexed::import_channels(
            engine,
            request.connection_id,
            network,
            LndChannelState::Open,
            &rows,
            request.hydrate,
        ),
        LndImportRecords::ClosedChannels(rows) => indexed::import_channels(
            engine,
            request.connection_id,
            network,
            LndChannelState::Closed,
            &rows,
            request.hydrate,
        ),
        LndImportRecords::Transactions(rows) => {
            let outcome = transactions::import(
                engine,
                request.connection_id,
                network,
                &rows,
                request.hydrate,
            )?;
            Ok(receipt(
                network,
                outcome.records,
                outcome.changed,
                outcome.skipped,
                outcome.review_rows,
                outcome.chain_fill,
            ))
        }
    }
}

fn resolve_target(
    engine: &Engine,
    request: &LndJsonImportRequest<'_>,
) -> Result<Network, LndJsonImportError> {
    if request.hydrate.is_some()
        && !matches!(
            request.dataset,
            LndImportDataset::Transactions
                | LndImportDataset::OpenChannels
                | LndImportDataset::ClosedChannels
        )
    {
        return Err(LndJsonImportError::Invalid(
            "transaction hydration applies only to LND transactions, open-channels and closed-channels imports",
        ));
    }
    let settings = load_active_settings(
        engine,
        request.connection_id,
        ConnectionKind::Lnd,
        "LND import requires an active LND connection",
    )
    .map_err(|rejection| match rejection {
        TargetRejection::Invalid(message) => LndJsonImportError::Invalid(message),
        TargetRejection::Storage(error) => LndJsonImportError::Storage(error),
    })?;
    if engine
        .store
        .lnd_archive_encoding(request.connection_id)?
        .is_some_and(|encoding| encoding != LndRecordEncoding::Json)
    {
        return Err(LndJsonImportError::Invalid(
            "this LND connection already stores protobuf sync records; JSON import cannot be mixed with gRPC/LNC sync on the same connection",
        ));
    }
    let configured = if let Some(ConnectionSettings::Lnd(cfg)) = settings {
        if cfg.transport != LndTransport::Rest {
            return Err(LndJsonImportError::Invalid(
                "this LND connection is configured for protobuf sync (gRPC/LNC); use a separate offline LND connection for raw JSON imports",
            ));
        }
        Some(cfg.network)
    } else {
        None
    };
    resolve_network(
        engine,
        request.connection_id,
        configured,
        request.network,
        "import network differs from this LND connection's configured network",
        "import network differs from this LND connection's existing imports",
    )
    .map_err(|rejection| match rejection {
        TargetRejection::Invalid(message) => LndJsonImportError::Invalid(message),
        TargetRejection::Storage(error) => LndJsonImportError::Storage(error),
    })
}

pub(super) const fn receipt(
    network: Network,
    records: usize,
    changed: bool,
    skipped: usize,
    review_rows: usize,
    chain_fill: Option<LndChainFill>,
) -> LndJsonImportReceipt {
    LndJsonImportReceipt {
        network,
        records,
        changed,
        skipped,
        review_rows,
        chain_fill_requested: match chain_fill {
            Some(fill) => Some(fill.requested),
            None => None,
        },
        chain_fill_committed: match chain_fill {
            Some(fill) => Some(fill.committed),
            None => None,
        },
    }
}
