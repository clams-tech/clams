#![doc = "Shared bounds, preview type and network resolution for offline node JSON imports."]

use bitcoin::Network;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::LndRecordKind;
use clams_storage_sqlite::api::catalogue::ConnectionSettings;
use clams_storage_sqlite::api::{ConnectionKind, ConnectionState, StorageError};
use serde::Serialize;

use crate::Engine;

pub(crate) const CHECKPOINT_CHUNK: usize = 1_000;
pub(crate) const MAX_IMPORT_BYTES: usize = clams_journal::statement::MAX_STATEMENT_ORIGINAL_BYTES;

#[doc = "Read-only preview of an offline LND or Core Lightning JSON import."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct NodeJsonImportPreview {
    #[doc = "Bitcoin network the import targets."]
    pub network: Network,
    #[doc = "Records that will be written to the archive."]
    pub records: usize,
    #[doc = "Inactive, non-settled or unconfirmed rows skipped by archive rules."]
    pub skipped: usize,
    #[doc = "Rows stored for review or lacking raw transaction bytes."]
    pub review_rows: usize,
    #[doc = "Existing archived snapshot rows that this snapshot import would replace."]
    pub existing_snapshot_rows: u64,
}

impl NodeJsonImportPreview {
    #[doc = "Builds a preview summary, querying existing archived rows when `snapshot_kind` is a snapshot dataset."]
    pub(crate) fn build(
        engine: &Engine,
        connection_id: ConnectionId,
        network: Network,
        snapshot_kind: Option<LndRecordKind>,
        (records, skipped, review_rows): (usize, usize, usize),
    ) -> Result<Self, StorageError> {
        let existing_snapshot_rows = match snapshot_kind {
            Some(kind) => engine.store.lnd_record_count(connection_id, kind)?,
            None => 0,
        };
        Ok(Self {
            network,
            records,
            skipped,
            review_rows,
            existing_snapshot_rows,
        })
    }
}

#[doc = "Rejection from resolving an offline node JSON import target."]
pub(crate) enum TargetRejection {
    Invalid(&'static str),
    Storage(StorageError),
}

impl From<StorageError> for TargetRejection {
    fn from(error: StorageError) -> Self {
        Self::Storage(error)
    }
}

pub(crate) fn load_active_settings(
    engine: &Engine,
    connection_id: ConnectionId,
    expected_kind: ConnectionKind,
    wrong_kind_error: &'static str,
) -> Result<Option<ConnectionSettings>, TargetRejection> {
    let read = engine.read()?;
    let descriptor = read
        .connection_descriptor(connection_id)?
        .filter(|item| {
            item.connection.kind == expected_kind
                && item.connection.state == ConnectionState::Active
        })
        .ok_or(TargetRejection::Invalid(wrong_kind_error))?;
    Ok(descriptor
        .configuration
        .and_then(|record| record.configuration.settings))
}

pub(crate) fn resolve_network(
    engine: &Engine,
    connection_id: ConnectionId,
    configured: Option<Network>,
    requested: Option<Network>,
    configured_mismatch: &'static str,
    stored_mismatch: &'static str,
) -> Result<Network, TargetRejection> {
    if let Some(configured) = configured {
        if requested.is_some_and(|network| network != configured) {
            return Err(TargetRejection::Invalid(configured_mismatch));
        }
        return Ok(configured);
    }
    let stored = engine.store.stored_bitcoin_network(connection_id)?;
    match (stored, requested) {
        (Some(bound), Some(given)) if bound != given => {
            Err(TargetRejection::Invalid(stored_mismatch))
        }
        (Some(bound), _) => Ok(bound),
        (None, Some(given)) => Ok(given),
        (None, None) => Ok(Network::Bitcoin),
    }
}
