#![doc = r" Configured NWC connections and their cursor-resumed archive sync."]

mod access;
mod config;
mod errors;
mod page;
mod runtime;
mod sync;
mod types;

pub use access::PreparedNwcSyncAccess;
pub use errors::NwcConnectionError;
pub use types::{ConfigureNwcConnectionRequest, NwcHistoryCoverage, NwcSyncSession, NwcSyncStatus};

use crate::connections::ConnectionStorageFailure;
use crate::connections::configuring::{ConfigurePlan, Configuring};
use crate::connections::node_connection::state::require_connection_kind;
use crate::{Engine, EngineRead};
use clams_ledger::ConnectionId;
use clams_ledger::Revision;
use clams_storage_sqlite::api::ConnectionKind;
use clams_storage_sqlite::api::catalogue::{
    CatalogueChangeSet, CatalogueMutation, ConnectionConfiguration, ConnectionSettings,
    NwcConnectionConfiguration, NwcSourceNamespace,
};
use clams_storage_sqlite::{ConnectionMaterial, ConnectionMaterialBinding};

#[doc = r" Derives the public client key used in an NWC source namespace."]
#[doc = r""]
#[doc = r" The parsed credential is dropped before return. Only the public x-only key"]
#[doc = r" leaves this boundary."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a noncanonical or invalid runtime client secret."]
pub fn derive_nwc_client_pubkey(client_secret_hex: &str) -> Result<[u8; 32], NwcConnectionError> {
    Ok(clams_nwc::NwcCredential::parse_hex(client_secret_hex)
        .map_err(NwcConnectionError::Credential)?
        .client_pubkey())
}

#[doc = r" Checks an NWC client secret and optional relay root against `settings` locally, without"]
#[doc = r" contacting a relay."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a secret for another client key or an invalid root bundle."]
pub(crate) fn check_credentials(
    settings: &NwcConnectionConfiguration,
    client_secret_hex: &str,
    additional_root_pem: Option<&[u8]>,
) -> Result<(), NwcConnectionError> {
    access::checked_access(settings, client_secret_hex, additional_root_pem).map(drop)
}

fn open_nwc_sync_session(
    state: config::ValidatedNwcState,
    credential: clams_nwc::NwcCredential,
    relay_settings: clams_nwc::relay::RelaySettings,
    proxy: Option<&clams_source::proxy::TorProxy>,
) -> Result<NwcSyncSession, NwcConnectionError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .map_err(NwcConnectionError::Runtime)?;
    Ok(NwcSyncSession {
        proxy: proxy.cloned(),
        state,
        credential,
        relay_settings,
        runtime,
        relay: None,
        traversal: None,
        finished: false,
        full: None,
    })
}

impl Engine {
    #[doc = r" Configures a registered NWC connection from the wallet's pairing string."]
    #[doc = r""]
    #[doc = r" The service key and relays become the settings; the client key derived from"]
    #[doc = r" the secret completes the reserved namespace. The secret is stored as private"]
    #[doc = r" connection material in the same transaction, so it stays out of backups. The"]
    #[doc = r" wallet's network is not configured: each sync stores the network it reports."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects an invalid pairing string, connection state, namespace ownership,"]
    #[doc = r" a missing Bitcoin asset, or an atomic storage conflict."]
    pub fn configure_nwc_connection(
        &mut self,
        request: &ConfigureNwcConnectionRequest,
    ) -> Result<Revision, NwcConnectionError> {
        let target = Configuring::Saved(request.connection_id);
        let plan = self.plan_nwc(target, &request.pairing)?;
        Ok(self
            .store_configuration(target, &plan)
            .map_err(ConnectionStorageFailure::Failed)?)
    }

    #[doc = r" Validates an NWC pairing string for `target` without writing it."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the rejections of [`Self::configure_nwc_connection`], before any write."]
    pub(crate) fn plan_nwc(
        &self,
        target: Configuring<'_>,
        pairing: &str,
    ) -> Result<ConfigurePlan, NwcConnectionError> {
        let connection_id = target.id();
        let pairing = clams_nwc::NwcPairing::parse(pairing).map_err(NwcConnectionError::Pairing)?;
        let configuration = NwcConnectionConfiguration {
            namespace: NwcSourceNamespace::try_new(
                pairing.service_pubkey(),
                pairing.client_pubkey(),
            )
            .map_err(crate::cause::because(
                NwcConnectionError::InvalidConfiguration,
            ))?,
            relays: pairing.relays().to_vec(),
        };
        config::validate_settings(&configuration)?;
        let read = self.read()?;
        let descriptor = target
            .descriptor(&read)?
            .ok_or(NwcConnectionError::MissingConnection)?;
        let (connection, current) =
            require_connection_kind::<NwcConnectionError>(descriptor, ConnectionKind::Nwc)?;
        super::bitcoin_asset::registered_native_bitcoin_asset(&read, NwcConnectionError::from)?;
        if let Some(owner) = config::source_owner(&read, &configuration)?
            && owner != connection_id
        {
            return Err(NwcConnectionError::SourceScopeOwnershipConflict(
                super::node_connection::ReservedSourceOwner::lookup(&read, Some(owner))?,
            ));
        }
        drop(read);
        let material = ConnectionMaterial {
            binding: ConnectionMaterialBinding {
                connection_id,
                generation: connection.generation,
                configuration_revision: current.revision,
                source: None,
            },
            rune: None,
            macaroon: None,
            lnc_pairing: None,
            client_secret: Some(pairing.client_secret_hex().as_bytes().to_vec()),
            password: None,
            ca: None,
            rpc_cookie: None,
            liquid_viewing: None,
            plugin_secret: None,
        };
        let mut updated = ConnectionConfiguration::new(
            connection_id,
            current.configuration.label,
            current.configuration.config_reference,
        )
        .with_settings(ConnectionSettings::Nwc(Box::new(configuration)));
        if let Some(source_override) = current.configuration.source_override {
            updated = updated.with_source_override(source_override);
        }
        Ok(ConfigurePlan {
            changes: CatalogueChangeSet {
                changes: vec![CatalogueMutation::PutConnectionConfiguration {
                    configuration: updated,
                }],
            },
            material: Some(material),
        })
    }

    #[doc = r" Opens a session pinned to one explicitly owned NWC connection."]
    #[doc = r""]
    #[doc = r" Opening validates the runtime credential and optional TLS root bundle but"]
    #[doc = r" performs no DNS, socket, or relay I/O; the first step connects to the relay."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects stale durable state, a mismatched credential, invalid trust input,"]
    #[doc = r" or current-thread runtime construction failure."]
    pub fn nwc_sync_session(
        &self,
        owned_connection: ConnectionId,
        client_secret_hex: &str,
        additional_root_pem: Option<&[u8]>,
    ) -> Result<NwcSyncSession, NwcConnectionError> {
        runtime::ensure_sync_context()?;
        let state = config::NATIVE.validated(&self.read()?, owned_connection)?;
        let prepared = access::prepare_access(state, client_secret_hex, additional_root_pem)?;
        let (state, credential, relay_settings) = prepared.into_parts();
        open_nwc_sync_session(state, credential, relay_settings, None)
    }

    #[doc = r" Consumes prepared local access after revalidating current connection authority."]
    #[doc = r""]
    #[doc = r" Connection identity and configuration are checked against a new current read"]
    #[doc = r" view. The captured value does not bind to a physical database root. Runtime"]
    #[doc = r" creation remains local; the first step connects to the relay."]
    #[doc = "The optional proxy routes onion relay traffic and target DNS through SOCKS5 without being persisted."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects an entered Tokio runtime, stale or invalid current state, or runtime"]
    #[doc = r" construction failure."]
    pub fn nwc_sync_session_from_access(
        &self,
        prepared: PreparedNwcSyncAccess,
        proxy: Option<&clams_source::proxy::TorProxy>,
    ) -> Result<NwcSyncSession, NwcConnectionError> {
        runtime::ensure_sync_context()?;
        let state = config::NATIVE.recheck(&self.read()?, prepared.captured_state())?;
        let (_, credential, relay_settings) = prepared.into_parts();
        open_nwc_sync_session(state, credential, relay_settings, proxy)
    }
}

impl EngineRead<'_> {
    #[doc = r" Prepares validated runtime material from the current NWC source authority."]
    #[doc = r""]
    #[doc = r" This performs local storage reads and bounded credential/trust validation,"]
    #[doc = r" but creates no runtime or relay client and performs no DNS, network, or"]
    #[doc = r" durable mutation. It may be called while a Tokio runtime is entered. The"]
    #[doc = r" opaque result retains the validated connection and configuration;"]
    #[doc = r" consuming it rechecks them against current state."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects missing or invalid source state, a mismatched credential, invalid"]
    #[doc = r" trust input, or local storage errors."]
    pub fn prepare_nwc_sync_access(
        &self,
        connection_id: ConnectionId,
        client_secret_hex: &str,
        additional_root_pem: Option<&[u8]>,
    ) -> Result<PreparedNwcSyncAccess, NwcConnectionError> {
        let state = config::NATIVE.validated(self, connection_id)?;
        access::prepare_access(state, client_secret_hex, additional_root_pem)
    }

    #[doc = r" Reads the Bitcoin network the NWC wallet reported on its last sync; `None` before the first sync."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects storage failures or a malformed stored network."]
    pub fn nwc_network(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<clams_source::BitcoinNetwork>, NwcConnectionError> {
        Ok(self.engine().store.nwc_network(connection_id)?)
    }

    #[doc = r" Reads the safe stored NWC cursor and archive size without endpoints, payloads, or credentials."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects malformed settings, namespace ownership, or storage failures."]
    pub fn nwc_sync_status(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<NwcSyncStatus>, NwcConnectionError> {
        if self.connection(connection_id)?.is_none() {
            return Ok(None);
        }
        let state = config::NATIVE.validated(self, connection_id)?;
        Ok(Some(config::status(self, &state)?))
    }
}
