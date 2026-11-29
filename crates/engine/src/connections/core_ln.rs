#![doc = r" Configured, explicitly owned Core Lightning sync and journal processing."]

mod access;
pub(crate) mod archive;
mod config;
mod errors;
mod import;
mod status;
mod sync;
mod types;

pub use clams_source::cln_rest::ClnImportDataset;
pub(crate) use config::{ValidatedCoreLnState, validated_core_ln_state};
pub use errors::CoreLnConnectionError;
pub use import::{
    CoreLnJsonImportError, CoreLnJsonImportPreview, CoreLnJsonImportReceipt,
    CoreLnJsonImportRequest,
};
pub use sync::{CoreLnStream, CoreLnSyncStats};
pub use types::{
    ConfigureCoreLnConnectionRequest, CoreLnSyncCompletion, CoreLnSyncProgress, CoreLnSyncSession,
    CoreLnSyncStatus,
};

use crate::connections::ConnectionStorageFailure;
use crate::connections::configuring::{ConfigurePlan, Configuring};
use crate::connections::node_connection::configure::NativeConfigure;
use crate::{Engine, EngineRead};
use clams_ledger::ConnectionId;
use clams_ledger::Revision;
use clams_storage_sqlite::api::catalogue::ConnectionSettings;

const NATIVE_WALLET_SOURCE_PREFIX: &str = "clams:core-ln:";

#[doc = r" Records requested per Core Lightning page, halved adaptively if a response exceeds the byte cap."]
pub(crate) const PAGE_SIZE: u16 = clams_source::cln_rest::MAX_PAGE_RECORDS;
#[doc = r" Rows accepted from the one current peer-channel snapshot."]
pub(crate) const MAX_PEER_CHANNELS: u16 = clams_source::cln_rest::MAX_PAGE_RECORDS;
#[doc = r" Exact response bytes retained from one Core Lightning response before decoding."]
pub(crate) const MAX_RESPONSE_BYTES: usize = clams_source::cln_rest::MAX_RESPONSE_BYTES;
#[doc = r" Per-request Core Lightning transport timeout."]
pub(crate) const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

pub(crate) fn native_wallet_source(connection: ConnectionId) -> String {
    format!("{NATIVE_WALLET_SOURCE_PREFIX}{connection}")
}

pub(crate) fn is_native_wallet_source(source: &str) -> bool {
    source.starts_with(NATIVE_WALLET_SOURCE_PREFIX)
}

#[doc = r" Maximum runtime Core Lightning CA input accepted by the owning transport."]
#[doc = r" Its bytes and path are never persisted."]
pub use clams_cln::ClnCreateRuneCommand;
pub use clams_cln::MAX_CLN_TLS_PEM_BYTES as MAX_CORE_LN_CA_BYTES;
#[doc = r" Maximum encoded runtime rune, excluding a caller-stripped line ending."]
pub const MAX_CORE_LN_RUNE_BYTES: usize = clams_cln::MAX_CLN_RUNE_BASE64_BYTES;

#[doc = r" Checks a rune's read-only profile authority and an optional CA against `settings` locally,"]
#[doc = r" without contacting the node."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a rune outside the configured profile, or a CA the transport does not accept."]
pub(crate) fn check_credentials(
    settings: &clams_storage_sqlite::api::catalogue::CoreLnConnectionConfiguration,
    rune: &str,
    ca_pem: Option<&[u8]>,
) -> Result<(), CoreLnConnectionError> {
    access::CoreLnClientAccess::prepare(settings, rune, ca_pem).map(drop)
}

impl Engine {
    #[doc = r" Saves validated, credential-free settings for a registered Core Lightning connection."]
    #[doc = r""]
    #[doc = r" The native protocol/node/network namespace is durably reserved to this"]
    #[doc = r" connection, including after deconfiguration or deletion. Source identity"]
    #[doc = r" remains immutable once a stream exists. Endpoint spelling is retained"]
    #[doc = r" exactly; the transport's parser validates it on every use."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects missing/inactive/wrong-kind connections, invalid settings, another"]
    #[doc = r" connection's reserved node history."]
    pub fn configure_core_ln_connection(
        &mut self,
        request: &ConfigureCoreLnConnectionRequest,
    ) -> Result<Revision, CoreLnConnectionError> {
        let target = Configuring::Saved(request.connection_id);
        let plan = self.plan_core_ln(target, &request.configuration)?;
        self.store_configuration(target, &plan).map_err(|error| {
            CoreLnConnectionError::Storage(ConnectionStorageFailure::Failed(error))
        })
    }

    #[doc = r" Validates core-ln settings for `target` without writing them."]
    #[doc = r" # Errors"]
    #[doc = r" Returns the rejections of the matching configure call, before any storage write."]
    pub(crate) fn plan_core_ln(
        &self,
        target: Configuring<'_>,
        configuration: &clams_storage_sqlite::api::catalogue::CoreLnConnectionConfiguration,
    ) -> Result<ConfigurePlan, CoreLnConnectionError> {
        if let Configuring::Saved(connection_id) = target
            && self
                .store
                .stored_bitcoin_network(connection_id)?
                .is_some_and(|bound| bound != configuration.network)
        {
            return Err(CoreLnConnectionError::InvalidConfiguration);
        }
        self.plan_native(&NativeConfigure {
            native: &config::NATIVE,
            wrap: ConnectionSettings::CoreLn,
            target,
            configuration,
            bitcoin_source: configuration.onchain_source_id,
            invalid_configuration: |rejection| {
                crate::cause::because(CoreLnConnectionError::InvalidConfiguration)(rejection)
            },
        })
    }

    #[doc = r" Opens one bounded synchronous client before starting or resuming a run."]
    #[doc = r""]
    #[doc = r" The selected connection is explicitly asserted economically owned. Runtime"]
    #[doc = r" rune and CA contents remain outside durable settings and diagnostics. A new"]
    #[doc = r" run may select new CA trust; stepping an existing run requires its exact trust."]
    #[doc = r" This constructor performs no network I/O."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid current state, rune authority, CA contents or client settings."]
    pub fn core_ln_sync_session(
        &self,
        owned_connection: ConnectionId,
        rune: &str,
        ca_pem: Option<&[u8]>,
    ) -> Result<CoreLnSyncSession, CoreLnConnectionError> {
        core_ln_sync_session_from_read(&self.read()?, owned_connection, rune, ca_pem)
    }

    #[doc = "Validates and previews an offline Core Lightning JSON export without modifying the archive."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects invalid connection state, network conflicts and malformed JSON."]
    pub fn preview_core_ln_json(
        &self,
        request: &CoreLnJsonImportRequest<'_>,
    ) -> Result<CoreLnJsonImportPreview, CoreLnJsonImportError> {
        import::preview(self, request)
    }

    #[doc = "Imports an offline Core Lightning JSON export into the native archive in bounded checkpoints."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects invalid connection state, network conflicts, malformed JSON or storage errors."]
    pub fn import_core_ln_json(
        &mut self,
        request: &CoreLnJsonImportRequest<'_>,
    ) -> Result<CoreLnJsonImportReceipt, CoreLnJsonImportError> {
        import::apply(self, request)
    }
}

#[doc = r" Validates one connection in the caller's committed snapshot and attaches its"]
#[doc = r" already captured runtime material to a bounded client without provider I/O."]
#[doc = r""]
#[doc = r" The resulting session owns its client and retained trust identity; rune and CA"]
#[doc = r" bytes remain runtime-only and are not persisted or formatted in diagnostics."]
#[doc = r" Callers must have asserted ownership of `owned_connection`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects missing, inactive, malformed, unowned or inconsistent state, invalid"]
#[doc = r" runtime authority, CA contents or client settings."]
pub(crate) fn core_ln_sync_session_from_read(
    read: &EngineRead<'_>,
    owned_connection: ConnectionId,
    rune: &str,
    ca_pem: Option<&[u8]>,
) -> Result<CoreLnSyncSession, CoreLnConnectionError> {
    let prepared = prepare_core_ln_sync_session_from_read(read, owned_connection, rune, ca_pem)?;
    prepared.into_session(None)
}

#[doc = r" Holds one validated Core Lightning source and its local, unconsumed client access."]
pub(crate) struct PreparedCoreLnSyncSession {
    state: ValidatedCoreLnState,
    access: access::CoreLnClientAccess,
}

impl PreparedCoreLnSyncSession {
    pub(crate) fn into_session(
        self,
        proxy: Option<&clams_source::proxy::TorProxy>,
    ) -> Result<CoreLnSyncSession, CoreLnConnectionError> {
        let client = self.access.into_client(proxy)?;
        Ok(CoreLnSyncSession {
            progress: Box::new(sync::Progress::new()),
            state: self.state,
            client,
        })
    }
}

#[doc = r" Validates one source and prepares its local client access without consuming it."]
pub(crate) fn prepare_core_ln_sync_session_from_read(
    read: &EngineRead<'_>,
    owned_connection: ConnectionId,
    rune: &str,
    ca_pem: Option<&[u8]>,
) -> Result<PreparedCoreLnSyncSession, CoreLnConnectionError> {
    let state = validated_core_ln_state(read, owned_connection)?;
    let access = access::CoreLnClientAccess::prepare(&state.settings, rune, ca_pem)?;
    Ok(PreparedCoreLnSyncSession { state, access })
}

impl EngineRead<'_> {
    #[doc = r" Reads safe configuration, partial traversal and independent cursor metadata."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects malformed settings, stale bindings and noncanonical native cursors."]
    pub fn core_ln_sync_status(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<CoreLnSyncStatus>, CoreLnConnectionError> {
        if self.connection(connection_id)?.is_none() {
            return Ok(None);
        }
        let state = validated_core_ln_state(self, connection_id)?;
        Ok(Some(status::status(self, &state)?))
    }
}
