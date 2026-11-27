#![doc = r" Application-owned account, asset, connection configuration and metadata ownership."]
#![doc = r""]
#![doc = r" Catalogue writes are bounded and atomic. Account changes validate the"]
#![doc = r" final graph, so callers can move children and delete a parent in one request."]
use crate::api::StorageError;
use clams_ledger::Revision;
use clams_ledger::{AccountId, AssetId, ConnectionId};
use serde::{Deserialize, Serialize};
use serialization::{
    account_id, asset_id, onchain_source_id, optional_account_id, required_option,
};
pub(crate) use serialization::{connection_id, connection_ids};
use std::collections::BTreeSet;
use validation::BoundedEncoding;
pub(crate) use validation::invalid;

mod accounts;
mod assets;
mod connections;
mod cursors;
mod mutations;
mod onchain;
mod ownership;
pub(crate) mod serialization;
mod validation;
mod watched_sources;

pub use accounts::{
    AccountDefinition, AccountDescriptionEdit, AccountKind, AccountOrigin, AccountRecord,
    AccountUpdate, MAX_CATALOGUE_ACCOUNTS, MAX_CATALOGUE_BYTES, MAX_CATALOGUE_CHANGES,
    MAX_ENTITY_METADATA_TARGETS, MAX_METADATA_OWNERS, NormalBalance,
};
pub use assets::{
    AssetClass, AssetDefinition, AssetIssuer, AssetRecord, AssetReference, AssetUnit, AssetUser,
    ValuationPolicy,
};
pub(crate) use connections::validate_configuration_reference;
pub use connections::{
    AddressConnectionConfiguration, BitcoinDescriptorConnectionConfiguration,
    BitcoinXpubConnectionConfiguration, ConfigurationReason, ConfigurationRule,
    ConnectionConfiguration, ConnectionConfigurationRecord, ConnectionSettings,
    ConnectionSyncState, CoreLnConnectionConfiguration, CoreLnTransport,
    CustomConnectionConfiguration, DescriptorWalletDefinition, FieldProblem,
    LightningNodeSourceNamespace, LiquidDerivedScript, LiquidDescriptorConnectionConfiguration,
    LiquidDescriptorMember, LndConnectionConfiguration, LndTransport, MAX_ADDRESS_INPUT_BYTES,
    MAX_ADDRESS_INPUTS, MAX_CONFIG_REFERENCE_BYTES, MAX_CONNECTION_ENDPOINT_BYTES,
    MAX_CONNECTION_LABEL_BYTES, MAX_CONNECTION_SETTINGS_BYTES, MAX_LIQUID_DERIVED_SCRIPTS,
    MAX_LIQUID_DESCRIPTOR_MEMBERS, MAX_RESPONSE_BODY_BYTES, MAX_SOURCE_OVERRIDE_BYTES,
    MAX_WALLET_BATCH_SIZE, MAX_WALLET_DEFINITION_BYTES, MAX_WALLET_DEFINITIONS, MAX_WALLET_MEMBERS,
    NwcConnectionConfiguration, NwcSourceNamespace, PhoenixdConnectionConfiguration,
    PluginConnectionConfiguration, SourceOverride, SuppliedAddressConfiguration,
    SuppliedDescriptorConfiguration, SuppliedLiquidDescriptorConfiguration,
    SuppliedXpubConfiguration, WalletDiscoveryPolicy, WalletDiscoveryTarget, WalletScriptType,
    XpubOrigin, XpubWalletDefinition, XpubWildcard, liquid_mainnet_genesis,
};
pub use cursors::{AccountCursor, AssetCursor};
pub use mutations::{AccountChildren, CatalogueChangeSet, CatalogueMutation};
pub use onchain::{
    BitcoinRpcSourceSettings, DEFAULT_ONCHAIN_SOURCE_TIMEOUT_SECONDS,
    MAX_ONCHAIN_SOURCE_LABEL_BYTES, MAX_ONCHAIN_SOURCE_TIMEOUT_SECONDS, MAX_ONCHAIN_TLS_BYTES,
    OnchainChain, OnchainServerSettings, OnchainSourceCursor, OnchainSourceDefinition,
    OnchainSourceKind, OnchainSourceRecord, OnchainSourceSettings, OnchainTls,
};
pub use ownership::{MetadataOwnership, MetadataTarget};
pub(crate) use validation::text;
use validation::{canonical_code, revision};
pub use watched_sources::{
    WatchedSource, WatchedSourceKind, WatchedSources, watches_bitcoin_scripts,
};
