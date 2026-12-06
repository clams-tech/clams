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
use crate::connections::configuring::{ConfigurePlan, Configuring};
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
const PAGE_SIZE: u16 = clams_source::phoenixd_native::MAX_PAGE_RECORDS;
#[doc = r" Exact response bytes retained from one Phoenixd response before decoding."]
const MAX_RESPONSE_BYTES: usize = clams_source::phoenixd_native::MAX_RESPONSE_BYTES;
#[doc = r" Per-request Phoenixd transport timeout."]
const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

#[doc = r" Checks a limited-access password and optional CA against `settings` locally, without"]
#[doc = r" contacting the node."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects an invalid password, endpoint or CA bundle."]
pub(crate) fn check_credentials(
    settings: &clams_storage_sqlite::api::catalogue::PhoenixdConnectionConfiguration,
    password: &str,
    additional_ca_pem: Option<&[u8]>,
) -> Result<(), PhoenixdConnectionError> {
    runtime::client_access(settings, password, additional_ca_pem).map(drop)
}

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
        let target = Configuring::Saved(request.connection_id);
        let plan = self.plan_phoenixd(target, &request.configuration)?;
        self.store_configuration(target, &plan).map_err(|error| {
            PhoenixdConnectionError::Storage(ConnectionStorageFailure::Failed(error))
        })
    }

    #[doc = r" Validates Phoenixd settings for `target` without writing them."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the rejections of [`Self::configure_phoenixd_connection`], before any write."]
    pub(crate) fn plan_phoenixd(
        &self,
        target: Configuring<'_>,
        configuration: &clams_storage_sqlite::api::catalogue::PhoenixdConnectionConfiguration,
    ) -> Result<ConfigurePlan, PhoenixdConnectionError> {
        config::validate_settings(configuration)?;
        let connection_id = target.id();
        let read = self.read()?;
        let descriptor = target
            .descriptor(&read)?
            .ok_or(PhoenixdConnectionError::MissingConnection)?;
        let (_, current) = require_connection_kind::<PhoenixdConnectionError>(
            descriptor,
            ConnectionKind::Phoenixd,
        )?;
        if read
            .engine()
            .store
            .statement_history_exists(connection_id)?
        {
            return Err(PhoenixdConnectionError::ConnectionUsesCsvImport);
        }
        super::bitcoin_asset::registered_native_bitcoin_asset(
            &read,
            PhoenixdConnectionError::from,
        )?;
        if let Some(owner) = config::source_owner(&read, configuration)?
            && owner != connection_id
        {
            return Err(PhoenixdConnectionError::SourceScopeOwnershipConflict(
                super::node_connection::ReservedSourceOwner::lookup(&read, Some(owner))?,
            ));
        }
        let mut updated = ConnectionConfiguration::new(
            connection_id,
            current.configuration.label,
            current.configuration.config_reference,
        )
        .with_settings(ConnectionSettings::Phoenixd(Box::new(
            configuration.clone(),
        )));
        if let Some(source_override) = current.configuration.source_override {
            updated = updated.with_source_override(source_override);
        }
        Ok(ConfigurePlan {
            changes: CatalogueChangeSet {
                changes: vec![CatalogueMutation::PutConnectionConfiguration {
                    configuration: updated,
                }],
            },
            material: None,
        })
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
