#![doc = r" Configured, explicitly owned LND sync and journal processing."]

mod access;
pub(crate) mod archive;
pub(crate) mod chain_fill;
mod import;
mod status;
pub use chain_fill::LndChainFill;
pub use clams_source::lnd_rest::LndImportDataset;
pub use import::{
    LndJsonImportError, LndJsonImportPreview, LndJsonImportReceipt, LndJsonImportRequest,
};
mod client;
mod config;
mod errors;
mod sync;
mod types;

pub use clams_lnd::grpc::LncPairingCredentials;

pub(crate) use config::{ValidatedLndState, validated_lnd_state};
pub use errors::{LndConnectionError, LndSelectionError};
pub use sync::{LndStream, LndSyncStats};
pub(crate) use types::LndSyncClient;
pub use types::{
    ConfigureLndConnectionRequest, LndSyncCompletion, LndSyncProgress, LndSyncSession,
    LndSyncStatus,
};

use crate::connections::ConnectionStorageFailure;
use crate::connections::configuring::{ConfigurePlan, Configuring};
use crate::connections::node_connection::configure::NativeConfigure;
use crate::{Engine, EngineRead};
use clams_ledger::ConnectionId;
use clams_ledger::Revision;
use clams_storage_sqlite::api::catalogue::ConnectionSettings;

#[doc = r" Records requested from one LND settlement history page."]
pub(crate) const PAGE_SIZE: u16 = clams_source::lnd_rest::MAX_PAGE_RECORDS;
#[doc = r" Records requested from one LND wallet transaction page; pages overlap by one row."]
pub(crate) const TRANSACTION_PAGE_SIZE: u16 = clams_source::lnd_rest::MAX_PAGE_RECORDS;
#[doc = r" Rows decoded from the unpaginated open-channel response."]
pub(crate) const MAX_OPEN_CHANNELS: u16 = clams_source::lnd_rest::MAX_PAGE_RECORDS;
#[doc = r" Rows decoded from the unpaginated closed-channel response."]
pub(crate) const MAX_CLOSED_CHANNELS: u16 = clams_source::lnd_rest::MAX_PAGE_RECORDS;
#[doc = r" Exact response bytes retained from one LND response before decoding."]
pub(crate) const MAX_RESPONSE_BYTES: usize = clams_source::lnd_rest::MAX_RESPONSE_BYTES;
#[doc = r" Per-request timeout for direct LND REST and gRPC transports."]
pub(crate) const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
#[doc = r" Per-request LNC timeout covering mailbox connect, Noise handshake and the RPC."]
pub(crate) const LNC_REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(90);

pub use clams_lnd::{LndBakeMacaroonCommand, MAX_LND_MACAROON_BYTES, MAX_LND_TLS_PEM_BYTES};

const WALLET_SOURCE_PREFIX: &str = "lnd-wallet-feed:";

#[doc = r" The archive evidence source naming the on-chain wallet of LND `connection`."]
pub(crate) fn wallet_source(connection: ConnectionId) -> String {
    format!("{WALLET_SOURCE_PREFIX}{connection}")
}

#[doc = r" Whether `source` names the on-chain wallet of an LND connection."]
pub(crate) fn is_wallet_source(source: &str) -> bool {
    source.starts_with(WALLET_SOURCE_PREFIX)
}

#[doc = r" Checks a macaroon's read-only profile authority and an optional CA against `settings`"]
#[doc = r" locally, without contacting the node."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a macaroon outside the configured profile, an LNC transport, or an invalid CA."]
pub(crate) fn check_macaroon(
    settings: &clams_storage_sqlite::api::catalogue::LndConnectionConfiguration,
    macaroon: &[u8],
    ca_pem: Option<&[u8]>,
) -> Result<(), LndConnectionError> {
    config::client(settings, macaroon, ca_pem).map(drop)
}

#[doc = r" Checks an LNC pairing and optional CA against `settings` locally: the pairing's"]
#[doc = r" `server_host` must match the configured mailbox. The handshake happens at sync."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects another transport, a pairing for another mailbox, or an invalid CA."]
pub(crate) fn check_lnc_pairing(
    settings: &clams_storage_sqlite::api::catalogue::LndConnectionConfiguration,
    pairing: clams_lnd::grpc::LncPairingCredentials,
    ca_pem: Option<&[u8]>,
) -> Result<(), LndConnectionError> {
    config::lnc_client(settings, pairing, ca_pem).map(drop)
}

impl Engine {
    #[doc = r" Saves validated, credential-free settings for a registered LND connection."]
    #[doc = r""]
    #[doc = r" The native node/network namespace is durably reserved to this connection,"]
    #[doc = r" including after deconfiguration or deletion. Source identity remains"]
    #[doc = r" immutable once a stream has accepted evidence; while every stream is"]
    #[doc = r" still empty, a transport change rewrites their identity. Endpoint"]
    #[doc = r" spelling is retained exactly; the transport's parser validates it on"]
    #[doc = r" every use."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects missing/inactive/wrong-kind connections, invalid settings, another"]
    #[doc = r" connection's reserved node history, a transport change after accepted"]
    #[doc = r" evidence."]
    pub fn configure_lnd_connection(
        &mut self,
        request: &ConfigureLndConnectionRequest,
    ) -> Result<Revision, LndConnectionError> {
        let target = Configuring::Saved(request.connection_id);
        let plan = self.plan_lnd(target, &request.configuration)?;
        self.store_configuration(target, &plan)
            .map_err(|error| LndConnectionError::Storage(ConnectionStorageFailure::Failed(error)))
    }

    #[doc = r" Validates lnd settings for `target` without writing them."]
    #[doc = r" # Errors"]
    #[doc = r" Returns the rejections of the matching configure call, before any storage write."]
    pub(crate) fn plan_lnd(
        &self,
        target: Configuring<'_>,
        configuration: &clams_storage_sqlite::api::catalogue::LndConnectionConfiguration,
    ) -> Result<ConfigurePlan, LndConnectionError> {
        if let Configuring::Saved(connection_id) = target {
            if self
                .store
                .stored_bitcoin_network(connection_id)?
                .is_some_and(|bound| bound != configuration.network)
            {
                return Err(LndConnectionError::InvalidConfiguration);
            }
            let expected = match configuration.transport {
                clams_storage_sqlite::api::catalogue::LndTransport::Rest => {
                    clams_storage_sqlite::LndRecordEncoding::Json
                }
                clams_storage_sqlite::api::catalogue::LndTransport::Grpc
                | clams_storage_sqlite::api::catalogue::LndTransport::Lnc => {
                    clams_storage_sqlite::LndRecordEncoding::Protobuf
                }
                _ => return Err(LndConnectionError::InvalidConfiguration),
            };
            if self
                .store
                .lnd_archive_encoding(connection_id)?
                .is_some_and(|encoding| encoding != expected)
            {
                return Err(LndConnectionError::TransportChangeAfterEvidence);
            }
        }
        self.plan_native(&NativeConfigure {
            native: &config::NATIVE,
            wrap: ConnectionSettings::Lnd,
            target,
            configuration,
            bitcoin_source: configuration.onchain_source_id,
            invalid_configuration: |rejection| {
                crate::cause::because(LndConnectionError::InvalidConfiguration)(rejection)
            },
        })
    }

    #[doc = r" Opens one bounded synchronous sync transport before starting or resuming a"]
    #[doc = r" run."]
    #[doc = r""]
    #[doc = r" The exact durable settings select the REST or direct-gRPC transport. The"]
    #[doc = r" selected connection is explicitly asserted economically owned. Runtime"]
    #[doc = r" macaroon and CA contents remain outside durable settings and diagnostics. A new"]
    #[doc = r" run may select new CA trust; stepping an existing run requires its exact trust."]
    #[doc = r" The gRPC transport drives its bounded async fetches from the synchronous"]
    #[doc = r" `step` on a current-thread runtime. Settlement and native profiles each"]
    #[doc = r" require read-only macaroon authority covering all profile methods."]
    #[doc = r" This constructor performs no network I/O."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid current state, macaroon authority, CA contents or client settings."]
    pub fn lnd_sync_session(
        &self,
        owned_connection: ConnectionId,
        macaroon: &[u8],
        ca_pem: Option<&[u8]>,
    ) -> Result<LndSyncSession, LndConnectionError> {
        lnd_sync_session_from_read(&self.read()?, owned_connection, macaroon, ca_pem)
    }

    #[doc = r" Opens one LNC session from runtime-only pairing credentials and optional PEM trust."]
    #[doc = r""]
    #[doc = r" The actual handshake macaroon is checked against the configured exact"]
    #[doc = r" settlement/native profile before the client issues its first RPC."]
    #[doc = r" Pairing credentials are not retained in storage or formatted in diagnostics."]
    #[doc = r" The optional PEM bundle is validated by the transport and only its SHA-256"]
    #[doc = r" identity is retained in the run; resume requires the same trust selection."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid current state, LNC transport selection, pairing material,"]
    #[doc = r" credential host or TLS trust."]
    pub fn lnd_lnc_sync_session(
        &self,
        owned_connection: ConnectionId,
        credentials: clams_lnd::grpc::LncPairingCredentials,
        ca_pem: Option<&[u8]>,
    ) -> Result<LndSyncSession, LndConnectionError> {
        lnd_lnc_sync_session_from_read(&self.read()?, owned_connection, credentials, ca_pem)
    }

    #[doc = "Validates and previews an offline LND JSON export without modifying the archive."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects invalid connection state, network/encoding conflicts, malformed JSON and bad flags."]
    pub fn preview_lnd_json(
        &self,
        request: &LndJsonImportRequest<'_>,
    ) -> Result<LndJsonImportPreview, LndJsonImportError> {
        import::preview(self, request)
    }

    #[doc = "Imports an offline LND JSON export into the native archive in bounded checkpoints."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects invalid connection state, network/encoding conflicts, malformed JSON, hydration or storage errors."]
    pub fn import_lnd_json(
        &mut self,
        request: &LndJsonImportRequest<'_>,
    ) -> Result<LndJsonImportReceipt, LndJsonImportError> {
        import::apply(self, request)
    }
}

#[doc = r" Validates one connection in the caller's committed snapshot and attaches its"]
#[doc = r" already captured runtime material to a bounded client without provider I/O."]
#[doc = r""]
#[doc = r" The resulting session owns its client and retained trust identity; macaroon"]
#[doc = r" and CA bytes remain runtime-only and are not persisted or formatted in"]
#[doc = r" diagnostics. Callers must have asserted ownership of `owned_connection`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects missing, inactive, malformed, unowned or inconsistent state, invalid"]
#[doc = r" runtime authority, CA contents or client settings."]
pub(crate) fn lnd_sync_session_from_read(
    read: &EngineRead<'_>,
    owned_connection: ConnectionId,
    macaroon: &[u8],
    ca_pem: Option<&[u8]>,
) -> Result<LndSyncSession, LndConnectionError> {
    let prepared = prepare_lnd_sync_session_from_read(read, owned_connection, macaroon, ca_pem)?;
    prepared.into_session(None)
}

#[doc = r" Holds one validated LND source and its local, unconsumed client access."]
pub(crate) struct PreparedLndSyncSession {
    state: ValidatedLndState,
    access: client::ClientAccess,
}

impl PreparedLndSyncSession {
    pub(crate) fn into_session(
        self,
        proxy: Option<&clams_source::proxy::TorProxy>,
    ) -> Result<LndSyncSession, LndConnectionError> {
        let client = self.access.into_client(proxy)?;
        Ok(LndSyncSession {
            progress: Box::new(sync::Progress::new()),
            state: self.state,
            client,
        })
    }
}

#[doc = r" Validates one source and prepares its local client access without consuming it."]
pub(crate) fn prepare_lnd_sync_session_from_read(
    read: &EngineRead<'_>,
    owned_connection: ConnectionId,
    macaroon: &[u8],
    ca_pem: Option<&[u8]>,
) -> Result<PreparedLndSyncSession, LndConnectionError> {
    let state = validated_lnd_state(read, owned_connection)?;
    let access = client::ClientAccess::Direct(config::client(&state.settings, macaroon, ca_pem)?);
    Ok(PreparedLndSyncSession { state, access })
}

#[doc = r" Opens an LNC session from runtime-only pairing credentials and optional PEM trust"]
#[doc = r" against the caller's committed snapshot, without provider I/O."]
#[doc = r""]
#[doc = r" Pairing credentials are consumed into the client and its redacted commitment;"]
#[doc = r" CA bytes are consumed into the owned client and trust digest."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects invalid current state, LNC transport selection, pairing material,"]
#[doc = r" credential host or TLS trust."]
pub(crate) fn lnd_lnc_sync_session_from_read(
    read: &EngineRead<'_>,
    owned_connection: ConnectionId,
    credentials: clams_lnd::grpc::LncPairingCredentials,
    ca_pem: Option<&[u8]>,
) -> Result<LndSyncSession, LndConnectionError> {
    let prepared =
        prepare_lnd_lnc_sync_session_from_read(read, owned_connection, credentials, ca_pem)?;
    prepared.into_session(None)
}

#[doc = r" Validates one source and prepares its local LNC access without consuming it."]
pub(crate) fn prepare_lnd_lnc_sync_session_from_read(
    read: &EngineRead<'_>,
    owned_connection: ConnectionId,
    credentials: clams_lnd::grpc::LncPairingCredentials,
    ca_pem: Option<&[u8]>,
) -> Result<PreparedLndSyncSession, LndConnectionError> {
    let state = validated_lnd_state(read, owned_connection)?;
    let access =
        client::ClientAccess::Lnc(config::lnc_client(&state.settings, credentials, ca_pem)?);
    Ok(PreparedLndSyncSession { state, access })
}

impl EngineRead<'_> {
    #[doc = r" Reads safe configuration, partial traversal and independent cursor metadata."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects malformed settings, stale bindings and noncanonical native cursors."]
    pub fn lnd_sync_status(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<LndSyncStatus>, LndConnectionError> {
        if self.connection(connection_id)?.is_none() {
            return Ok(None);
        }
        let state = validated_lnd_state(self, connection_id)?;
        Ok(Some(status::status(self, &state)?))
    }
}
