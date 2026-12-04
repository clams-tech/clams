#![doc = "Offline import and preview of raw Core Lightning JSON exports into the native archive."]

mod write;

use bitcoin::Network;
use clams_ledger::ConnectionId;
use clams_source::cln_rest::{ClnImportDataset, decode_import_dataset};
use clams_storage_sqlite::api::catalogue::ConnectionSettings;
use clams_storage_sqlite::api::{ConnectionKind, StorageError};
use clams_storage_sqlite::{LndChannelState, LndRecordKind};
use serde::Serialize;
use thiserror::Error;

use super::CoreLnConnectionError;
use crate::Engine;
use crate::connections::node_connection::offline_import::{
    CHECKPOINT_CHUNK, MAX_IMPORT_BYTES, NodeJsonImportPreview, TargetRejection,
    load_active_settings, resolve_network,
};

#[doc = "Read-only preview of an offline Core Lightning JSON import."]
pub type CoreLnJsonImportPreview = NodeJsonImportPreview;

#[doc = "One offline Core Lightning JSON export file and its target connection and dataset."]
#[non_exhaustive]
#[derive(Debug)]
pub struct CoreLnJsonImportRequest<'a> {
    #[doc = "Active Core Lightning connection that owns the exported records."]
    pub connection_id: ConnectionId,
    #[doc = "Native Core Lightning dataset carried by `bytes`."]
    pub dataset: ClnImportDataset,
    #[doc = "Bitcoin network for the first import on an unconfigured Core Lightning connection; defaults to `Network::Bitcoin`."]
    pub network: Option<Network>,
    #[doc = "Raw UTF-8 JSON bytes (top-level array or native RPC response object), within 64 MiB."]
    pub bytes: &'a [u8],
}

impl<'a> CoreLnJsonImportRequest<'a> {
    #[doc = "Builds an offline Core Lightning JSON import request."]
    #[must_use]
    pub const fn new(
        connection_id: ConnectionId,
        dataset: ClnImportDataset,
        bytes: &'a [u8],
    ) -> Self {
        Self {
            connection_id,
            dataset,
            network: None,
            bytes,
        }
    }

    #[doc = "Sets the fallback Bitcoin network for an unconfigured Core Lightning connection."]
    #[must_use]
    pub const fn with_network(mut self, network: Option<Network>) -> Self {
        self.network = network;
        self
    }
}

#[doc = "Outcome of an applied offline Core Lightning JSON import."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct CoreLnJsonImportReceipt {
    #[doc = "Bitcoin network bound to the connection."]
    pub network: Network,
    #[doc = "Records written or checked in this import."]
    pub records: usize,
    #[doc = "Whether the archive changed."]
    pub changed: bool,
    #[doc = "Pending, non-settled or unconfirmed rows skipped."]
    pub skipped: usize,
    #[doc = "Rows stored for review."]
    pub review_rows: usize,
}

#[doc = "Why an offline Core Lightning JSON import was rejected."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum CoreLnJsonImportError {
    #[doc = "Connection state or network constraint was violated."]
    #[error("{0}")]
    Invalid(&'static str),
    #[doc = "The JSON export failed Core Lightning structure or identity decoding."]
    #[error(transparent)]
    Decode(#[from] clams_source::cln_rest::DecodeError),
    #[doc = "A wallet transaction row failed consensus or native field decoding."]
    #[error(transparent)]
    Transaction(#[from] CoreLnConnectionError),
    #[doc = "The archive rejected the write or could not be read."]
    #[error(transparent)]
    Storage(#[from] StorageError),
}

pub(super) fn preview(
    engine: &Engine,
    request: &CoreLnJsonImportRequest<'_>,
) -> Result<CoreLnJsonImportPreview, CoreLnJsonImportError> {
    let network = resolve_target(engine, request)?;
    let decoded = decode_import_dataset(request.dataset, request.bytes, MAX_IMPORT_BYTES)?;
    let snapshot_kind = match request.dataset {
        ClnImportDataset::OpenChannels => Some(LndRecordKind::Channels(LndChannelState::Open)),
        ClnImportDataset::ClosedChannels => Some(LndRecordKind::Channels(LndChannelState::Closed)),
        ClnImportDataset::WalletOutputs => Some(LndRecordKind::WalletOutputs),
        ClnImportDataset::Invoices
        | ClnImportDataset::Payments
        | ClnImportDataset::Forwards
        | ClnImportDataset::ChannelMoves
        | ClnImportDataset::ChainMoves
        | ClnImportDataset::Transactions => None,
    };
    let counts = write::inspect_decoded(&decoded)?;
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
    request: &CoreLnJsonImportRequest<'_>,
) -> Result<CoreLnJsonImportReceipt, CoreLnJsonImportError> {
    let network = resolve_target(engine, request)?;
    let decoded = decode_import_dataset(request.dataset, request.bytes, MAX_IMPORT_BYTES)?;
    write::apply_decoded(engine, request.connection_id, network, decoded)
}

fn resolve_target(
    engine: &Engine,
    request: &CoreLnJsonImportRequest<'_>,
) -> Result<Network, CoreLnJsonImportError> {
    let settings = load_active_settings(
        engine,
        request.connection_id,
        ConnectionKind::CoreLn,
        "Core Lightning import requires an active Core Lightning connection",
    )
    .map_err(|rejection| match rejection {
        TargetRejection::Invalid(message) => CoreLnJsonImportError::Invalid(message),
        TargetRejection::Storage(error) => CoreLnJsonImportError::Storage(error),
    })?;
    let configured = if let Some(ConnectionSettings::CoreLn(cfg)) = settings {
        Some(cfg.network)
    } else {
        None
    };
    resolve_network(
        engine,
        request.connection_id,
        configured,
        request.network,
        "import network differs from this Core Lightning connection's configured network",
        "import network differs from this Core Lightning connection's existing imports",
    )
    .map_err(|rejection| match rejection {
        TargetRejection::Invalid(message) => CoreLnJsonImportError::Invalid(message),
        TargetRejection::Storage(error) => CoreLnJsonImportError::Storage(error),
    })
}
