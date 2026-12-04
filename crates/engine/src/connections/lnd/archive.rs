#![doc = r" Reads LND records from the compact archive for journal processing."]

pub(crate) mod observations;

pub(crate) use observations::{
    ArchiveSource, archived_records_map, record_count, visit_archived_records,
    visit_archived_records_map,
};

use bitcoin::Network;
use clams_ledger::ConnectionId;
use clams_source::ParticipantId;
use clams_storage_sqlite::api::{
    IngestSourceScope, StorageError,
    catalogue::{LndConnectionConfiguration, LndTransport},
};

#[doc = r" Configured sync settings or an offline JSON import binding behind an LND archive read."]
#[derive(Clone)]
pub(crate) enum ArchiveBinding {
    Configured(LndConnectionConfiguration),
    Offline { network: Network },
}

impl ArchiveBinding {
    pub(crate) const fn network(&self) -> Network {
        match self {
            Self::Configured(settings) => settings.network,
            Self::Offline { network } => *network,
        }
    }

    pub(crate) const fn transport(&self) -> LndTransport {
        match self {
            Self::Configured(settings) => settings.transport,
            Self::Offline { .. } => LndTransport::Rest,
        }
    }

    pub(crate) fn source_scope(
        &self,
        connection_id: ConnectionId,
    ) -> Result<IngestSourceScope, StorageError> {
        match self {
            Self::Configured(settings) => settings.source_scope(),
            Self::Offline { network } => {
                let participant = ParticipantId::new(&format!("lnd-offline:{connection_id}"))
                    .map_err(StorageError::invalid_because(
                        "invalid offline LND participant",
                    ))?;
                IngestSourceScope::try_new(
                    &clams_source::lnd_rest::source_version(),
                    (*network).into(),
                    &participant,
                )
            }
        }
    }
}

#[doc = r" Settings or offline binding of the archived LND source behind a planned journal build."]
#[derive(Clone)]
pub(crate) struct ArchiveInput {
    pub(crate) binding: ArchiveBinding,
}
