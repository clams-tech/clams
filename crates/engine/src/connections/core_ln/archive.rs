#![doc = r" Reads Core Lightning records from the compact archive for journal processing."]

mod native;
pub(crate) mod observations;

pub(crate) use native::{
    native_archive, native_records, native_transaction, reported_tip, row_txid,
};
pub(crate) use observations::{
    ArchiveSource, archived_records_map, record_count, visit_archived_records_map,
};

use bitcoin::Network;
use clams_ledger::ConnectionId;
use clams_source::ParticipantId;
use clams_storage_sqlite::api::{
    IngestSourceScope, StorageError, catalogue::CoreLnConnectionConfiguration,
};

#[doc = r" Configured sync settings or an offline JSON import binding behind a Core Lightning archive read."]
#[derive(Clone)]
pub(crate) enum ArchiveBinding {
    Configured(CoreLnConnectionConfiguration),
    Offline { network: Network },
}

impl ArchiveBinding {
    pub(crate) const fn network(&self) -> Network {
        match self {
            Self::Configured(settings) => settings.network,
            Self::Offline { network } => *network,
        }
    }

    pub(crate) fn source_scope(
        &self,
        connection_id: ConnectionId,
    ) -> Result<IngestSourceScope, StorageError> {
        match self {
            Self::Configured(settings) => settings.source_scope(),
            Self::Offline { network } => {
                let participant = ParticipantId::new(&format!("cln-offline:{connection_id}"))
                    .map_err(StorageError::invalid_because(
                        "invalid offline Core Lightning participant",
                    ))?;
                IngestSourceScope::try_new(
                    &clams_source::cln_rest::source_version(),
                    (*network).into(),
                    &participant,
                )
            }
        }
    }
}

#[doc = r" Settings or offline binding of the archived Core Lightning source behind a planned journal build."]
#[derive(Clone)]
pub(crate) struct ArchiveInput {
    pub(crate) binding: ArchiveBinding,
}
