#![doc = r" Credential-free Phoenixd session state and bounded native raw sync."]

mod config;
mod errors;
mod page;
mod runtime;
mod sync;
mod types;

pub use errors::PhoenixdConnectionError;
pub(crate) use runtime::PreparedPhoenixdRuntimeAccess;
pub use types::{
    ConfigurePhoenixdConnectionRequest, PhoenixdHistoryCoverage, PhoenixdRuntimeAccess,
    PhoenixdSyncSession, PhoenixdSyncStatus,
};

use crate::connections::ConnectionStorageFailure;
use crate::connections::node_connection::state::require_connection_kind;
use crate::{Engine, EngineRead};
use clams_ledger::ConnectionId;
use clams_ledger::Revision;
use clams_storage_sqlite::PhoenixdDirection;
use clams_storage_sqlite::api::ConnectionKind;
use clams_storage_sqlite::api::catalogue::{
    CatalogueChangeSet, CatalogueMutation, ConnectionConfiguration, ConnectionSettings,
};

#[doc = r" Records requested from one Phoenixd payment-list page."]
const PAGE_SIZE: u16 = 100;
#[doc = r" Exact response bytes retained from one Phoenixd response before decoding."]
const MAX_RESPONSE_BYTES: usize = clams_source::phoenixd_native::MAX_RESPONSE_BYTES;
#[doc = r" Per-request Phoenixd transport timeout."]
const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

impl Engine {
    #[doc = r" Saves validated credential-free Phoenixd settings for a registered connection."]
    #[doc = r""]
    #[doc = r" The native node namespace is durably reserved to this connection. Passwords,"]
    #[doc = r" authorization headers, and certificate bytes never enter catalogue state."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid settings, connection state, or namespace ownership."]
    pub fn configure_phoenixd_connection(
        &mut self,
        request: &ConfigurePhoenixdConnectionRequest,
    ) -> Result<Revision, PhoenixdConnectionError> {
        config::validate_settings(&request.configuration)?;
        let read = self.read()?;
        let descriptor = read
            .connection_descriptor(request.connection_id)?
            .ok_or(PhoenixdConnectionError::MissingConnection)?;
        let (_, current) = require_connection_kind::<PhoenixdConnectionError>(
            descriptor,
            ConnectionKind::Phoenixd,
        )?;
        if read
            .engine()
            .store
            .statement_history_exists(request.connection_id)?
        {
            return Err(PhoenixdConnectionError::ConnectionUsesCsvImport);
        }
        super::bitcoin_asset::registered_native_bitcoin_asset(
            &read,
            PhoenixdConnectionError::from,
        )?;
        if config::source_owner(&read, &request.configuration)?
            .is_some_and(|owner| owner != request.connection_id)
        {
            return Err(PhoenixdConnectionError::SourceScopeOwnershipConflict);
        }
        drop(read);
        self.apply_catalogue(&CatalogueChangeSet {
            changes: vec![CatalogueMutation::PutConnectionConfiguration {
                configuration: ConnectionConfiguration {
                    connection_id: request.connection_id,
                    label: current.configuration.label,
                    config_reference: current.configuration.config_reference,
                    source_override: current.configuration.source_override,
                    settings: Some(ConnectionSettings::Phoenixd(Box::new(
                        request.configuration.clone(),
                    ))),
                },
            }],
        })
        .map_err(|error| PhoenixdConnectionError::Storage(ConnectionStorageFailure::Failed(error)))
    }

    #[doc = r" Opens an offline Phoenixd session pinned to current credential-free state."]
    #[doc = r""]
    #[doc = r" Opening performs no DNS, socket, credential, or certificate work."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects missing, inactive, malformed, unowned, or inconsistent durable state."]
    pub fn phoenixd_sync_session(
        &self,
        owned_connection: ConnectionId,
    ) -> Result<PhoenixdSyncSession, PhoenixdConnectionError> {
        Ok(PhoenixdSyncSession {
            state: config::NATIVE.validated(&self.read()?, owned_connection)?,
            remaining: vec![PhoenixdDirection::Incoming, PhoenixdDirection::Outgoing],
            active: None,
            full: None,
        })
    }
}

impl EngineRead<'_> {
    #[doc = r" Reads safe durable Phoenixd state without endpoint, response, or credential data."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects malformed settings or ownership."]
    pub fn phoenixd_sync_status(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<PhoenixdSyncStatus>, PhoenixdConnectionError> {
        if self.connection(connection_id)?.is_none() {
            return Ok(None);
        }
        let state = config::NATIVE.validated(self, connection_id)?;
        Ok(Some(config::status(self, &state)?))
    }
}
