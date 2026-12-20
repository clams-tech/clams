#![doc = "Typed connection registration, display labels, source records and sync workflows."]

pub mod runtime_material;

pub(crate) mod bitcoin_policy;
mod cause;
pub(crate) mod configuring;
mod custom;
mod setup;
pub use setup::{ConnectionSetup, ConnectionSetupError};
mod credentials;
pub use credentials::{ConnectionCredentials, CredentialFile};
mod failure_class;
pub(crate) mod full_resync;
pub(crate) mod node_connection;
pub use cause::ConnectionCause;
pub use node_connection::ReservedSourceOwner;
mod rejection;
pub use rejection::ConfigurationRejection;
pub(crate) use rejection::reject;
mod registration_conflict;
pub use registration_conflict::{ConnectionRegistrationConflict, ConnectionRegistrationError};
mod source_identity;
pub use source_identity::SourceIdentityConflict;
pub(crate) use source_identity::{require_unclaimed, watched_sources};
mod storage_failure;
pub use storage_failure::ConnectionStorageFailure;
mod sync_execution;
pub use sync_execution::{SyncAdmissionError, SyncExecution, SyncStop};

mod sync;
pub use sync::*;

pub(crate) mod core_ln;
pub use core_ln::{
    ClnCreateRuneCommand, ClnImportDataset, ConfigureCoreLnConnectionRequest,
    CoreLnConnectionError, CoreLnJsonImportError, CoreLnJsonImportPreview, CoreLnJsonImportReceipt,
    CoreLnJsonImportRequest, CoreLnStream, CoreLnSyncCompletion, CoreLnSyncProgress,
    CoreLnSyncSession, CoreLnSyncStats, CoreLnSyncStatus, MAX_CORE_LN_CA_BYTES,
    MAX_CORE_LN_RUNE_BYTES,
};

pub(crate) mod archived_record;
pub(crate) mod bitcoin_asset;
pub(crate) mod lightning_records;
mod record_movements;
mod records;
pub use bitcoin_asset::UnregisteredBitcoinAsset;
pub use records::{ConnectionRecordKind, ConnectionSourceRecord};
mod label_listing;
mod last_sync;
mod material_presence;
pub use last_sync::LastSync;
pub use material_presence::ConnectionMaterialPresence;
mod native_progress;
pub use native_progress::NativeSyncProgress;
pub(crate) mod onchain_source;
pub use onchain_source::{
    DefaultOnchainSourceError, OnchainSourceCandidate, OnchainTlsError, onchain_tls_ca,
};

pub(crate) mod lightning_csv;
pub(crate) mod lnd;
pub use lnd::{
    ConfigureLndConnectionRequest, LncPairingCredentials, LndBakeMacaroonCommand, LndChainFill,
    LndConnectionError, LndImportDataset, LndJsonImportError, LndJsonImportPreview,
    LndJsonImportReceipt, LndJsonImportRequest, LndSelectionError, LndStream, LndSyncCompletion,
    LndSyncProgress, LndSyncSession, LndSyncStats, LndSyncStatus, MAX_LND_MACAROON_BYTES,
    MAX_LND_TLS_PEM_BYTES,
};

pub(crate) mod phoenixd;
pub use phoenixd::{
    ConfigurePhoenixdConnectionRequest, PhoenixdConnectionError, PhoenixdHistoryCoverage,
    PhoenixdRuntimeAccess, PhoenixdSyncSession, PhoenixdSyncStatus,
};

mod address;
pub(crate) mod bitcoind_sync;
pub(crate) mod chain_archive;
pub use chain_archive::ChainArchiveStatus;
pub mod chain_sync;
pub mod electrum_sync;
pub mod esplora_sync;
pub mod liquid_sync;
pub(crate) use address::configured_address_scripts;
pub use address::{AddressConnectionError, ConfigureAddressConnectionRequest};
mod liquid_descriptor;
pub(crate) use liquid_descriptor::viewing_members;
pub use liquid_descriptor::{
    ConfigureLiquidDescriptorConnectionRequest, LiquidDescriptorConnectionError,
    LiquidDescriptorShape, LiquidDescriptorSyncStatus, inspect_liquid_descriptor,
};
mod wallet;
pub use clams_bitcoin_wallet::definition::DescriptorPaths;
pub(crate) use wallet::wallet_bip329_origin;
pub use wallet::{
    BitcoinXpubShape, ConfigureDescriptorConnectionRequest, ConfigureXpubConnectionRequest,
    WalletConnectionError, inspect_bitcoin_descriptor, inspect_bitcoin_xpub,
};

use crate::{Engine, EngineRead};
use clams_ledger::ConnectionId;
use clams_ledger::{Generation, Revision};
use clams_storage_sqlite::api::catalogue::{
    ConnectionConfiguration, ConnectionConfigurationRecord, ConnectionSettings,
    MAX_CONNECTION_LABEL_BYTES,
};
use clams_storage_sqlite::api::{
    ConnectionCursor, ConnectionKind, ConnectionRecord, ConnectionState, Page, PageLimit,
    PreparedConnection, StorageError,
};
use serde::Serialize;

#[doc = r" Connection identity and display label for normal journal processing."]
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct RegisterConnectionRequest {
    #[doc = r" Never-reused connection identity."]
    pub connection_id: ConnectionId,
    #[doc = r" Adapter family; recognition does not imply a live adapter is implemented."]
    pub kind: ConnectionKind,
    #[doc = r" Nonsecret display label."]
    pub label: String,
}

impl RegisterConnectionRequest {
    #[doc = r" Builds a registration request for a connection identity, kind, and display label."]
    #[must_use]
    pub fn new(
        connection_id: ConnectionId,
        kind: ConnectionKind,
        label: impl Into<String>,
    ) -> Self {
        Self {
            connection_id,
            kind,
            label: label.into(),
        }
    }
}

#[doc = r" Identity and optional display configuration from one committed read view."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConnectionDescriptor {
    #[doc = r" Stable kind, current configuration reference and lifecycle generation."]
    pub connection: ConnectionRecord,
    #[doc = r" Separate catalogue and successful-sync revisions, if catalogued."]
    pub configuration: Option<ConnectionConfigurationRecord>,
}

impl Engine {
    #[doc = "Changes an active connection's display label without changing its provider settings or journal freshness."]
    #[doc = "Returns whether the label changed; the current label writes nothing."]
    #[doc = "# Errors"]
    #[doc = "Rejects invalid labels, a label another live connection holds, and missing or inactive connections; returns storage failures."]
    pub fn rename_connection(
        &mut self,
        id: ConnectionId,
        label: &str,
    ) -> Result<bool, StorageError> {
        self.store.rename_connection(id, label)
    }

    #[doc = "Validates changing an active connection's display label without writing."]
    #[doc = "Returns whether the label would change."]
    #[doc = "# Errors"]
    #[doc = "Rejects invalid labels, a label another live connection holds, and missing or inactive connections; returns storage failures."]
    pub fn preview_rename_connection(
        &mut self,
        id: ConnectionId,
        label: &str,
    ) -> Result<bool, StorageError> {
        self.store.preview_rename_connection(id, label)
    }

    #[doc = r" Registers identity and label atomically without network access or credentials, and returns the new root revision."]
    #[doc = r""]
    #[doc = r" The generated configuration reference is a nonsecret local identity. Kind"]
    #[doc = r" selects a sync family; source versions still select decoders, and"]
    #[doc = r" economic ownership and settlement remain separate explicit inputs."]
    #[doc = r" An existing identity cannot be registered again."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`ConnectionRegistrationError::Conflict`] when the identity already names a"]
    #[doc = r" connection, and bounded-label or storage errors."]
    pub fn register_connection(
        &mut self,
        request: &RegisterConnectionRequest,
    ) -> Result<Revision, ConnectionRegistrationError> {
        let prepared = self.registration(request)?;
        Ok(self.create_connection(&prepared)?)
    }

    #[doc = r" Registers a River connection as [`Self::register_connection`] does, adding the book's USD"]
    #[doc = r" fiat asset in the same write when the book has no asset coded USD, since River prices"]
    #[doc = r" its trades in USD."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the errors of [`Self::register_connection`], and invalid input when `request` is"]
    #[doc = r" not of the River kind."]
    pub fn add_river_connection(
        &mut self,
        request: &RegisterConnectionRequest,
    ) -> Result<Revision, ConnectionRegistrationError> {
        if request.kind != ConnectionKind::River {
            return Err(StorageError::InvalidInput(
                "add_river_connection registers only River connections".into(),
            )
            .into());
        }
        let prepared = self.registration(request)?;
        if let Some(definition) = custom::missing_river_usd(&self.read()?)? {
            let changes = clams_storage_sqlite::api::catalogue::CatalogueChangeSet {
                changes: vec![
                    clams_storage_sqlite::api::catalogue::CatalogueMutation::PutAsset {
                        definition,
                    },
                ],
            };
            return Ok(self
                .store
                .configure_connection(Some(&prepared), &changes, None)?);
        }
        Ok(self.create_connection(&prepared)?)
    }

    #[doc = r" Registers a plugin connection that syncs through the installed connector `plugin`, with no"]
    #[doc = r" endpoint and no option choices, as [`Self::register_connection`] registers other kinds. The"]
    #[doc = r" plugin need not be installed yet; sync names it when it is missing, checks the settings"]
    #[doc = r" against its manifest, and asks for authorization until a credential is saved. Use"]
    #[doc = r" [`Self::add_plugin_connection`] to give settings checked at registration."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the errors of [`Self::register_connection`], and invalid input when `request`"]
    #[doc = r" is not of the plugin kind."]
    pub fn register_plugin_connection(
        &mut self,
        request: &RegisterConnectionRequest,
        plugin: &clams_journal::plugin::PluginId,
    ) -> Result<Revision, ConnectionRegistrationError> {
        let mut prepared = self.registration(request)?;
        if let Some(configuration) = prepared.configuration.as_mut() {
            configuration.settings = Some(ConnectionSettings::Plugin(
                clams_storage_sqlite::api::catalogue::PluginConnectionConfiguration::default(),
            ));
        }
        Ok(self
            .store
            .create_plugin_connection(&prepared, plugin, None)?)
    }

    fn registration(
        &self,
        request: &RegisterConnectionRequest,
    ) -> Result<PreparedConnection, ConnectionRegistrationError> {
        if request.label.len() > MAX_CONNECTION_LABEL_BYTES {
            return Err(StorageError::LimitExceeded {
                resource: "connection label bytes",
                maximum: u64::try_from(MAX_CONNECTION_LABEL_BYTES).unwrap_or(u64::MAX),
                actual: u64::try_from(request.label.len()).unwrap_or(u64::MAX),
            }
            .into());
        }
        let reference = format!("clams:connection:v1:{}", request.connection_id);
        if let Some(conflict) = registration_conflict::existing_conflict(self, request)? {
            return Err(conflict.into());
        }
        let prepared = PreparedConnection {
            connection: ConnectionRecord {
                id: request.connection_id,
                kind: request.kind,
                config_reference: reference.clone(),
                generation: Generation(1),
                state: ConnectionState::Active,
            },
            configuration: Some(ConnectionConfiguration::new(
                request.connection_id,
                request.label.clone(),
                reference,
            )),
        };
        Ok(prepared)
    }
}

impl EngineRead<'_> {
    #[doc = r" Reads connection identity and optional display configuration in this snapshot."]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid stored references or backend errors."]
    pub fn connection_descriptor(
        &self,
        id: ConnectionId,
    ) -> Result<Option<ConnectionDescriptor>, StorageError> {
        self.connection(id)?
            .map(|connection| descriptor(connection, self.connection_configuration(id)?))
            .transpose()
    }

    #[doc = r" Pages descriptors in connection-ID order with a shared aggregate byte budget."]
    #[doc = r""]
    #[doc = r" At most one connection page and one equally bounded configuration batch"]
    #[doc = r" are read. Cursors retain the underlying root/snapshot binding. Deleted"]
    #[doc = r" connections remain visible with their lifecycle state."]
    #[doc = r" # Errors"]
    #[doc = r" Returns stale cursors, combined page overflow, inconsistent references or backend errors."]
    pub fn connection_descriptors(
        &self,
        cursor: Option<&ConnectionCursor>,
        limit: PageLimit,
    ) -> Result<Page<ConnectionDescriptor, ConnectionCursor>, StorageError> {
        let page = self.connections(cursor, limit)?;
        let ids = page
            .items
            .iter()
            .map(|connection| connection.id)
            .collect::<Vec<_>>();
        let configurations = self.connection_configurations_batch(&ids, limit)?;
        if configurations.len() != page.items.len() {
            return Err(StorageError::InvalidInput(
                "connection configuration batch changed requested cardinality".into(),
            ));
        }
        let mut items = Vec::with_capacity(page.items.len());
        for (connection, configuration) in page.items.into_iter().zip(configurations) {
            let value = descriptor(connection, configuration)?;
            items.push(value);
        }
        Ok(Page {
            items,
            next: page.next,
        })
    }
}

fn descriptor(
    connection: ConnectionRecord,
    configuration: Option<ConnectionConfigurationRecord>,
) -> Result<ConnectionDescriptor, StorageError> {
    if configuration.as_ref().is_some_and(|record| {
        record.configuration.connection_id != connection.id
            || record.configuration.config_reference != connection.config_reference
    }) {
        return Err(StorageError::InvalidInput(
            "connection configuration differs from current connection reference".into(),
        ));
    }
    Ok(ConnectionDescriptor {
        connection,
        configuration,
    })
}

mod nwc;
pub use nwc::{
    ConfigureNwcConnectionRequest, NwcConnectionError, NwcHistoryCoverage, NwcSyncSession,
    NwcSyncStatus, PreparedNwcSyncAccess, derive_nwc_client_pubkey,
};

pub(crate) mod plugin;
pub use plugin::{
    AUTHORIZATION_POLL_INTERVAL, AuthorizationOutcome, MAX_PLUGIN_SECRET_BYTES,
    PendingAuthorization, PluginAuthorizationError, PluginConnectionError, PluginSetup,
    PluginSetupError, PluginSyncStats, PreviousRevocation, Revocation,
};
